use crate::sync::SyncState;
use crate::vault::{Files, Origin, Vault, VaultEvent};
use crate::{VaultRemote, WikiConfig, WikiError, WikiSync};
use std::sync::Arc;
use tokio::sync::broadcast;

/// An open wiki vault. The first process to open a root is the writer; the
/// others are readers and never write into the vault.
pub struct Wiki {
    vault: Vault,
    sync: SyncState,
}

pub struct WikiBuilder {
    config: WikiConfig,
    remote: Option<Arc<dyn VaultRemote>>,
}

impl Wiki {
    pub fn builder(config: WikiConfig) -> WikiBuilder {
        WikiBuilder {
            config,
            remote: None,
        }
    }

    /// Synchronization with the vault's git remote.
    pub fn sync(&self) -> WikiSync<'_> {
        WikiSync {
            vault: &self.vault,
            state: &self.sync,
        }
    }

    /// File operations; changes are attributed to `Origin::Server`.
    pub fn files(&self) -> Files<'_> {
        Files::new(&self.vault, Origin::Server)
    }

    pub fn subscribe(&self) -> broadcast::Receiver<VaultEvent> {
        self.vault.subscribe()
    }

    /// Report vault-relative paths changed by another process or tool.
    /// Returns `false` when every path is a write this process made itself.
    pub fn notice_external<I>(&self, paths: I) -> Result<bool, WikiError>
    where
        I: IntoIterator,
        I::Item: AsRef<str>,
    {
        self.vault.notice_external(paths)
    }

    pub fn is_writable(&self) -> bool {
        self.vault.is_writable()
    }

    /// Try to become the writer; `Ok(false)` while another process holds the lock.
    pub fn try_acquire_write(&self) -> Result<bool, WikiError> {
        self.vault.try_acquire_write()
    }
}

impl WikiBuilder {
    /// The port through which sync reaches git; without it sync is disabled.
    pub fn remote(mut self, remote: Arc<dyn VaultRemote>) -> Self {
        self.remote = Some(remote);
        self
    }

    pub fn open(self) -> Result<Wiki, WikiError> {
        let vault = Vault::open(&self.config.root)?;
        let sync = SyncState::new(self.remote, vault.subscribe());
        Ok(Wiki { vault, sync })
    }
}
