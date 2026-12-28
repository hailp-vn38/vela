//! Reading, writing, moving and deleting documents.

use super::{Applied, DocPath, Origin, Page, Revision, Vault, VaultEvent};
use crate::WikiError;
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

static TEMP_FILE_ID: AtomicU64 = AtomicU64::new(0);

fn write_atomic(target: &Path, content: &[u8]) -> Result<(), WikiError> {
    let parent = target
        .parent()
        .ok_or_else(|| WikiError::InvalidPath(target.display().to_string()))?;
    let file_name = target
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| WikiError::InvalidPath(target.display().to_string()))?;
    let id = TEMP_FILE_ID.fetch_add(1, Ordering::Relaxed);
    let temp = parent.join(format!(".{file_name}.wiki-tmp-{}-{id}", std::process::id()));
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)
        .map_err(WikiError::io)?;
    if let Err(error) = file.write_all(content).and_then(|()| file.sync_all()) {
        let _ = std::fs::remove_file(&temp);
        return Err(WikiError::io(error));
    }
    drop(file);
    std::fs::rename(&temp, target).map_err(|error| {
        let _ = std::fs::remove_file(&temp);
        WikiError::io(error)
    })
}

fn read_optional(path: &Path) -> Result<Option<Vec<u8>>, WikiError> {
    match std::fs::read(path) {
        Ok(content) => Ok(Some(content)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(WikiError::io(error)),
    }
}

impl Vault {
    /// Hook run after a change reached disk; the index attaches here.
    pub(super) fn after_change(&self, paths: &[String]) {
        if let Some(hook) = self.change_hook.get() {
            hook(paths);
        }
    }

    pub(super) fn read_page(&self, path: &DocPath) -> Result<Page, WikiError> {
        self.validate_target(path)?;
        let bytes = read_optional(&self.disk_path(path))?
            .ok_or_else(|| WikiError::NotFound(path.to_vault_string()))?;
        let content = String::from_utf8(bytes)
            .map_err(|_| WikiError::Io(format!("{} is not valid UTF-8", path.to_vault_string())))?;
        Ok(Page {
            path: path.to_vault_string(),
            revision: Revision::of(content.as_bytes()),
            content,
        })
    }

    pub(super) fn exists(&self, path: &DocPath) -> Result<bool, WikiError> {
        self.validate_target(path)?;
        Ok(self.disk_path(path).is_file())
    }

    pub(super) fn write(
        &self,
        origin: Origin,
        path: &DocPath,
        content: &str,
        expect: Option<&Revision>,
    ) -> Result<Applied, WikiError> {
        self.write_if(origin, path, content, |target| {
            let Some(expected) = expect else {
                return Ok(());
            };
            let current = read_optional(target)?
                .ok_or_else(|| WikiError::NotFound(path.to_vault_string()))?;
            let current = Revision::of(&current);
            if &current != expected {
                return Err(WikiError::Conflict { current });
            }
            Ok(())
        })
    }

    /// Write a new document; fails with `AlreadyExists` instead of replacing one.
    pub(super) fn create(
        &self,
        origin: Origin,
        path: &DocPath,
        content: &str,
    ) -> Result<Applied, WikiError> {
        self.write_if(origin, path, content, |target| {
            if target.exists() {
                return Err(WikiError::AlreadyExists(path.to_vault_string()));
            }
            Ok(())
        })
    }

    /// `check` sees the target while the write lock is held, so nothing changes in between.
    fn write_if(
        &self,
        origin: Origin,
        path: &DocPath,
        content: &str,
        check: impl FnOnce(&std::path::Path) -> Result<(), WikiError>,
    ) -> Result<Applied, WikiError> {
        self.require_writable()?;
        let _guard = self.lock_writes()?;
        self.validate_target(path)?;
        let target = self.disk_path(path);
        check(&target)?;
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(WikiError::io)?;
        }
        self.validate_target(path)?;
        write_atomic(&target, content.as_bytes())?;
        let paths = vec![path.to_vault_string()];
        self.published(origin, &paths);
        Ok(Applied {
            paths,
            revision: Some(Revision::of(content.as_bytes())),
        })
    }

    /// Write a generated catalog (`wiki/index.md`): atomic and remembered as our own
    /// write, but with no change event and no index hook, so one change stays one event.
    pub(super) fn write_generated(&self, path: &DocPath, content: &str) -> Result<(), WikiError> {
        self.require_writable()?;
        let _guard = self.lock_writes()?;
        self.validate_target(path)?;
        let target = self.disk_path(path);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(WikiError::io)?;
        }
        write_atomic(&target, content.as_bytes())?;
        let _ = self.record_self_writes(&[path.to_vault_string()]);
        Ok(())
    }

    pub(super) fn move_file(
        &self,
        origin: Origin,
        from: &DocPath,
        to: &DocPath,
    ) -> Result<Applied, WikiError> {
        self.require_writable()?;
        let _guard = self.lock_writes()?;
        self.validate_target(from)?;
        self.validate_target(to)?;
        if from.scope() != to.scope() {
            return Err(WikiError::InvalidPath(
                "move must stay within one scope".into(),
            ));
        }
        let (source, target) = (self.disk_path(from), self.disk_path(to));
        if !source.is_file() {
            return Err(WikiError::NotFound(from.to_vault_string()));
        }
        if from != to && target.exists() {
            return Err(WikiError::InvalidPath(format!(
                "move target already exists: {}",
                to.to_vault_string()
            )));
        }
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(WikiError::io)?;
        }
        self.validate_target(to)?;
        std::fs::rename(&source, &target).map_err(WikiError::io)?;
        self.prune_empty_parents(from);
        let mut paths = vec![from.to_vault_string(), to.to_vault_string()];
        paths.dedup();
        self.published(origin, &paths);
        Ok(Applied {
            paths,
            revision: None,
        })
    }

    pub(super) fn delete(&self, origin: Origin, path: &DocPath) -> Result<Applied, WikiError> {
        self.require_writable()?;
        let _guard = self.lock_writes()?;
        self.validate_target(path)?;
        let target = self.disk_path(path);
        if !target.is_file() {
            return Err(WikiError::NotFound(path.to_vault_string()));
        }
        std::fs::remove_file(&target).map_err(WikiError::io)?;
        self.prune_empty_parents(path);
        let paths = vec![path.to_vault_string()];
        self.published(origin, &paths);
        Ok(Applied {
            paths,
            revision: None,
        })
    }

    /// Remove now-empty folders left behind, stopping at the scope directory.
    fn prune_empty_parents(&self, path: &DocPath) {
        let Some(dir) = path.scope().dir() else {
            return;
        };
        let scope_root = self.root.join(dir);
        let mut current = self.disk_path(path).parent().map(Path::to_path_buf);
        while let Some(folder) = current {
            if folder == scope_root || !folder.starts_with(&scope_root) {
                break;
            }
            if std::fs::remove_dir(&folder).is_err() {
                break;
            }
            current = folder.parent().map(Path::to_path_buf);
        }
    }

    fn published(&self, origin: Origin, paths: &[String]) {
        let _ = self.record_self_writes(paths);
        self.after_change(paths);
        let _ = self.events.send(VaultEvent::Changed {
            paths: paths.to_vec(),
            origin,
        });
    }

    pub(crate) fn lock_writes(&self) -> Result<std::sync::MutexGuard<'_, ()>, WikiError> {
        self.write_lock
            .lock()
            .map_err(|_| WikiError::Io("vault write lock poisoned".into()))
    }
}
