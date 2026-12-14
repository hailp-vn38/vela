//! Git-backed synchronization of a writable vault. Every git operation goes
//! through the `VaultRemote` port; this crate runs no process.

mod configure;
mod merge;
mod remote;
mod resolve;
mod run;
mod schedule;
#[cfg(feature = "test-support")]
mod scripted;
mod state;
mod text;
mod types;

pub use remote::{MergeOutcome, PushOutcome, RemoteError, VaultRemote};
pub use schedule::SyncScheduler;
#[cfg(feature = "test-support")]
pub use scripted::ScriptedRemote;
pub(crate) use state::SyncState;
pub use text::{classify_stderr, is_unsafe_remote, safe_remote, sanitize};
pub use types::*;

use crate::vault::Vault;
use tokio::sync::broadcast;

/// `wiki.sync()`: synchronization of the vault with its git remote.
pub struct WikiSync<'a> {
    pub(crate) vault: &'a Vault,
    pub(crate) state: &'a SyncState,
    pub(crate) maintain: crate::maintain::Maintain<'a>,
}

impl WikiSync<'_> {
    pub fn status(&self) -> SyncStatus {
        self.state.status()
    }

    pub fn subscribe(&self) -> broadcast::Receiver<SyncStatus> {
        self.state.subscribe()
    }

    /// The active local branch, so hosts can restore their settings.
    pub fn current_branch(&self) -> Result<Option<String>, SyncError> {
        let Some(remote) = &self.state.remote else {
            return Ok(None);
        };
        Ok(remote.current_branch(self.vault.root())?)
    }

    /// The configured `origin` URL; one carrying credentials is refused.
    pub fn current_remote(&self) -> Result<Option<String>, SyncError> {
        let Some(remote) = &self.state.remote else {
            return Ok(None);
        };
        let url = remote.remote_url(self.vault.root())?;
        match url {
            Some(url) if is_unsafe_remote(&url) => Err(SyncError::UnsafeRemote(safe_remote(&url))),
            other => Ok(other.filter(|url| !url.is_empty())),
        }
    }
}
