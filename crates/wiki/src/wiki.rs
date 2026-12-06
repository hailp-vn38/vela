use crate::vault::{Files, Origin, Vault, VaultEvent};
use crate::{WikiConfig, WikiError};
use tokio::sync::broadcast;

/// An open wiki vault. The first process to open a root is the writer; the
/// others are readers and never write into the vault.
pub struct Wiki {
    vault: Vault,
}

pub struct WikiBuilder {
    config: WikiConfig,
}

impl Wiki {
    pub fn builder(config: WikiConfig) -> WikiBuilder {
        WikiBuilder { config }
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
    pub fn open(self) -> Result<Wiki, WikiError> {
        Ok(Wiki {
            vault: Vault::open(&self.config.root)?,
        })
    }
}
