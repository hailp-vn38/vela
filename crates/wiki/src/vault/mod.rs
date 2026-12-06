//! Vault: safe file access under `<root>/sources` and `<root>/wiki`, the
//! writer lock, revisions and change events.

mod changes;
mod events;
mod files;
mod lock;
mod paths;
mod topic_source;
mod tree;
mod types;

#[cfg(test)]
mod tests;

pub use files::Files;
pub use paths::{DocPath, Scope};
pub use topic_source::{WriteTopicSource, WrittenTopicSource};
pub use types::{Applied, Origin, Page, Revision, TreeNode, VaultEvent};

use crate::WikiError;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use tokio::sync::broadcast;

pub(crate) struct Vault {
    root: PathBuf,
    write_lock: Mutex<()>,
    events: broadcast::Sender<VaultEvent>,
    lock_file: Mutex<Option<std::fs::File>>,
    writable: AtomicBool,
    self_writes: Mutex<HashMap<PathBuf, Option<Revision>>>,
    change_hook: OnceLock<ChangeHook>,
}

type ChangeHook = Box<dyn Fn(&[String]) + Send + Sync>;

impl Vault {
    pub(crate) fn open(root: &Path) -> Result<Self, WikiError> {
        std::fs::create_dir_all(root).map_err(WikiError::io)?;
        let root = root.canonicalize().map_err(WikiError::io)?;
        for folder in ["sources", "wiki"] {
            let scoped = root.join(folder);
            if scoped.exists()
                && !scoped
                    .canonicalize()
                    .map_err(WikiError::io)?
                    .starts_with(&root)
            {
                return Err(WikiError::InvalidPath(scoped.display().to_string()));
            }
        }
        let lock_file = lock::try_lock_vault(&root)?;
        let writable = lock_file.is_some();
        if writable {
            create_scope_dirs(&root)?;
        }
        let (events, _) = broadcast::channel(64);
        Ok(Self {
            root,
            write_lock: Mutex::new(()),
            events,
            lock_file: Mutex::new(lock_file),
            writable: AtomicBool::new(writable),
            self_writes: Mutex::new(HashMap::new()),
            change_hook: OnceLock::new(),
        })
    }

    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    /// Run `hook` with the vault-relative paths after every change that reached disk.
    pub(crate) fn set_change_hook(&self, hook: impl Fn(&[String]) + Send + Sync + 'static) {
        let _ = self.change_hook.set(Box::new(hook));
    }

    pub(crate) fn is_writable(&self) -> bool {
        self.writable.load(Ordering::Acquire)
    }

    pub(crate) fn try_acquire_write(&self) -> Result<bool, WikiError> {
        if self.is_writable() {
            return Ok(true);
        }
        let mut lock_file = self
            .lock_file
            .lock()
            .map_err(|_| WikiError::Io("vault lock handle poisoned".into()))?;
        if self.is_writable() {
            return Ok(true);
        }
        let Some(file) = lock::try_lock_vault(&self.root)? else {
            return Ok(false);
        };
        create_scope_dirs(&self.root)?;
        *lock_file = Some(file);
        self.writable.store(true, Ordering::Release);
        let _ = self.events.send(VaultEvent::Lock { writable: true });
        Ok(true)
    }

    pub(crate) fn require_writable(&self) -> Result<(), WikiError> {
        if self.is_writable() {
            Ok(())
        } else {
            Err(WikiError::ReadOnly)
        }
    }
}

fn create_scope_dirs(root: &Path) -> Result<(), WikiError> {
    for folder in ["sources", "wiki"] {
        std::fs::create_dir_all(root.join(folder)).map_err(WikiError::io)?;
    }
    Ok(())
}
