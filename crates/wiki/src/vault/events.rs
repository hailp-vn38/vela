//! Change notifications and suppression of watcher events for our own writes.

use super::{DocPath, Revision, Vault, VaultEvent};
use crate::WikiError;
use std::path::PathBuf;
use tokio::sync::broadcast;

impl Vault {
    pub(crate) fn subscribe(&self) -> broadcast::Receiver<VaultEvent> {
        self.events.subscribe()
    }

    /// A watcher saw `paths` change. Paths whose content matches what this
    /// process last wrote are ignored; the rest are announced as external.
    pub(crate) fn notice_external<I>(&self, paths: I) -> Result<bool, WikiError>
    where
        I: IntoIterator,
        I::Item: AsRef<str>,
    {
        let paths = paths
            .into_iter()
            .map(|path| DocPath::parse(path.as_ref()).map(|doc| doc.vault_relative()))
            .collect::<Result<Vec<PathBuf>, _>>()?;
        if paths.is_empty() {
            return Ok(false);
        }
        let _guard = self.lock_writes()?;
        let mut external = Vec::new();
        let mut self_writes = self
            .self_writes
            .lock()
            .map_err(|_| WikiError::Io("vault self-write set poisoned".into()))?;
        for relative in paths {
            let current = self.revision_on_disk(&relative)?;
            match self_writes.get(&relative) {
                Some(written) if written == &current => continue,
                Some(_) => {
                    self_writes.remove(&relative);
                }
                None => {}
            }
            external.push(relative.display().to_string());
        }
        drop(self_writes);
        if external.is_empty() {
            return Ok(false);
        }
        self.after_change(&external);
        let _ = self.events.send(VaultEvent::External { paths: external });
        Ok(true)
    }

    pub(super) fn record_self_writes(&self, paths: &[String]) -> Result<(), WikiError> {
        let mut self_writes = self
            .self_writes
            .lock()
            .map_err(|_| WikiError::Io("vault self-write set poisoned".into()))?;
        for path in paths {
            let relative = PathBuf::from(path);
            let revision = self.revision_on_disk(&relative)?;
            self_writes.insert(relative, revision);
        }
        Ok(())
    }

    fn revision_on_disk(&self, relative: &PathBuf) -> Result<Option<Revision>, WikiError> {
        match std::fs::read(self.root.join(relative)) {
            Ok(content) => Ok(Some(Revision::of(&content))),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(WikiError::io(error)),
        }
    }
}
