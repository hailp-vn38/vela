//! The port through which `wiki` reaches a git remote. The crate never runs
//! a process; an adapter implements this trait.

use super::text::{classify_stderr, sanitize};
use super::{GitAuthor, SyncError, SyncErrorKind};
use std::path::{Path, PathBuf};
use thiserror::Error;

/// A failure reported by an adapter, already classified.
#[derive(Debug, Clone, Error)]
#[error("{message}")]
pub struct RemoteError {
    pub kind: SyncErrorKind,
    /// For `Timeout` this names the operation that timed out.
    pub message: String,
}

impl RemoteError {
    pub fn new(kind: SyncErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }

    /// Classify raw `git` stderr: credentials are redacted and the text decides the kind.
    pub fn from_stderr(stderr: &str) -> Self {
        let message = sanitize(stderr);
        let message = if message.is_empty() {
            "git exited unsuccessfully".to_string()
        } else {
            message
        };
        Self::new(classify_stderr(&message), message)
    }
}

impl From<RemoteError> for SyncError {
    fn from(error: RemoteError) -> Self {
        let RemoteError { kind, message } = error;
        match kind {
            SyncErrorKind::GitMissing => Self::GitMissing,
            SyncErrorKind::ReadOnly => Self::ReadOnly,
            SyncErrorKind::Auth => Self::Auth(message),
            SyncErrorKind::Network => Self::Network(message),
            SyncErrorKind::Timeout => Self::Timeout { command: message },
            SyncErrorKind::UnsafeRemote => Self::UnsafeRemote(message),
            SyncErrorKind::Vault => Self::Vault(message),
            SyncErrorKind::FileTooLarge | SyncErrorKind::Git => Self::Git(message),
        }
    }
}

pub enum MergeOutcome {
    Merged,
    /// The merge stopped with these paths unmerged (vault-relative); the
    /// merge is still open for `finish_merge` or `abort_merge`.
    Conflicted(Vec<PathBuf>),
}

pub enum PushOutcome {
    Pushed,
    /// The remote has commits the vault lacks; fetch, merge and push again.
    Rejected,
}

/// Every git operation `sync` needs, one typed method each. `root` is the
/// vault root, which must own its repository.
///
/// Adapters own the git binary, environment, credentials, timeouts and error
/// classification. Calls are blocking.
pub trait VaultRemote: Send + Sync {
    /// Fails with `GitMissing` when git is unavailable.
    fn version(&self) -> Result<(), RemoteError>;
    /// `None` when `root` is not a repository or HEAD is detached.
    fn current_branch(&self, root: &Path) -> Result<Option<String>, RemoteError>;
    /// URL of `origin`; `None` when there is no repository or no such remote.
    fn remote_url(&self, root: &Path) -> Result<Option<String>, RemoteError>;
    /// Whether the repository containing `root` is the one rooted at `root`.
    fn owns_repository(&self, root: &Path) -> Result<bool, RemoteError>;
    fn init(&self, root: &Path, branch: &str) -> Result<(), RemoteError>;
    /// Add `origin`, or change its URL when it exists.
    fn set_remote(&self, root: &Path, url: &str) -> Result<(), RemoteError>;
    /// Drop `.wiki/` and `.wiki.lock` from the index.
    fn untrack_local_state(&self, root: &Path) -> Result<(), RemoteError>;
    /// Check out `branch`, creating it when missing.
    fn switch_branch(&self, root: &Path, branch: &str) -> Result<(), RemoteError>;
    /// Reachability and credentials of `origin/<branch>`.
    fn check_remote(&self, root: &Path, branch: &str) -> Result<(), RemoteError>;
    /// Modified, staged and untracked paths (not ignored); empty when clean.
    fn changed_paths(&self, root: &Path) -> Result<Vec<PathBuf>, RemoteError>;
    fn stage_all(&self, root: &Path) -> Result<(), RemoteError>;
    fn staged_paths(&self, root: &Path) -> Result<Vec<PathBuf>, RemoteError>;
    /// Commit what is staged; `false` when nothing was committed.
    fn commit(
        &self,
        root: &Path,
        message: &str,
        author: Option<&GitAuthor>,
    ) -> Result<bool, RemoteError>;
    /// Current HEAD revision.
    fn head(&self, root: &Path) -> Result<String, RemoteError>;
    /// Fetch `origin/<branch>`. A branch the remote does not have yet is not an error.
    fn fetch(&self, root: &Path, branch: &str) -> Result<(), RemoteError>;
    fn has_remote_branch(&self, root: &Path, branch: &str) -> Result<bool, RemoteError>;
    /// Merge `origin/<branch>`, allowing unrelated histories. Failures other
    /// than content conflicts abort the merge and return an error.
    fn merge(
        &self,
        root: &Path,
        branch: &str,
        author: Option<&GitAuthor>,
    ) -> Result<MergeOutcome, RemoteError>;
    /// Blob of `path` at merge stage 2 (ours) or 3 (theirs).
    fn merge_stage(
        &self,
        root: &Path,
        stage: u8,
        path: &Path,
    ) -> Result<Option<Vec<u8>>, RemoteError>;
    /// Subject line of the commit being merged.
    fn merge_source_subject(&self, root: &Path) -> Result<Option<String>, RemoteError>;
    /// Stage everything and commit the open merge.
    fn finish_merge(&self, root: &Path, author: Option<&GitAuthor>) -> Result<(), RemoteError>;
    fn abort_merge(&self, root: &Path) -> Result<(), RemoteError>;
    /// Paths changed between `rev` and HEAD.
    fn changed_since(&self, root: &Path, rev: &str) -> Result<Vec<PathBuf>, RemoteError>;
    fn push(&self, root: &Path, branch: &str) -> Result<PushOutcome, RemoteError>;
    /// Commits `(ahead, behind)` of HEAD relative to `origin/<branch>`.
    fn ahead_behind(&self, root: &Path, branch: &str) -> Result<(u32, u32), RemoteError>;
}
