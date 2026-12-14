//! A `VaultRemote` that records calls and returns scripted results (feature `test-support`).

use super::{GitAuthor, MergeOutcome, PushOutcome, RemoteError, SyncErrorKind, VaultRemote};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Mutex,
};

#[derive(Default)]
struct Script {
    calls: Vec<String>,
    failures: HashMap<String, RemoteError>,
    changed: Vec<PathBuf>,
    remote_url: Option<String>,
    push_rejections: usize,
    /// `(ahead, behind)` of an existing remote branch; `None`: no remote branch.
    remote_branch: Option<(u32, u32)>,
}

/// Records the order of port calls. Every method succeeds with an empty
/// result unless scripted otherwise.
#[derive(Default)]
pub struct ScriptedRemote {
    script: Mutex<Script>,
}

impl ScriptedRemote {
    pub fn new() -> Self {
        Self::default()
    }

    /// Make `method` fail with `kind` every time it is called.
    pub fn fail(&self, method: &str, kind: SyncErrorKind, message: &str) {
        self.with(|script| {
            script
                .failures
                .insert(method.into(), RemoteError::new(kind, message));
        });
    }

    /// Paths reported by `changed_paths` and `staged_paths`.
    pub fn set_changed(&self, paths: Vec<PathBuf>) {
        self.with(|script| script.changed = paths);
    }

    pub fn set_remote_url(&self, url: &str) {
        self.with(|script| script.remote_url = Some(url.into()));
    }

    /// The next `count` pushes are rejected.
    pub fn reject_pushes(&self, count: usize) {
        self.with(|script| script.push_rejections = count);
    }

    /// The remote has the branch, with HEAD `ahead` and `behind` it.
    pub fn set_remote_branch(&self, ahead: u32, behind: u32) {
        self.with(|script| script.remote_branch = Some((ahead, behind)));
    }

    /// Calls so far, in order; they are cleared.
    pub fn take_calls(&self) -> Vec<String> {
        self.with(|script| std::mem::take(&mut script.calls))
    }

    pub fn count(&self, method: &str) -> usize {
        self.with(|script| script.calls.iter().filter(|call| *call == method).count())
    }

    fn with<T>(&self, action: impl FnOnce(&mut Script) -> T) -> T {
        action(&mut self.script.lock().expect("script lock"))
    }

    fn call<T>(&self, method: &str, ok: impl FnOnce(&mut Script) -> T) -> Result<T, RemoteError> {
        self.with(|script| {
            script.calls.push(method.into());
            match script.failures.get(method) {
                Some(error) => Err(error.clone()),
                None => Ok(ok(script)),
            }
        })
    }
}

impl VaultRemote for ScriptedRemote {
    fn version(&self) -> Result<(), RemoteError> {
        self.call("version", |_| ())
    }
    fn current_branch(&self, _: &Path) -> Result<Option<String>, RemoteError> {
        self.call("current_branch", |_| Some("main".into()))
    }
    fn remote_url(&self, _: &Path) -> Result<Option<String>, RemoteError> {
        self.call("remote_url", |script| script.remote_url.clone())
    }
    fn owns_repository(&self, _: &Path) -> Result<bool, RemoteError> {
        self.call("owns_repository", |_| true)
    }
    fn init(&self, _: &Path, _: &str) -> Result<(), RemoteError> {
        self.call("init", |_| ())
    }
    fn set_remote(&self, _: &Path, _: &str) -> Result<(), RemoteError> {
        self.call("set_remote", |_| ())
    }
    fn untrack_local_state(&self, _: &Path) -> Result<(), RemoteError> {
        self.call("untrack_local_state", |_| ())
    }
    fn switch_branch(&self, _: &Path, _: &str) -> Result<(), RemoteError> {
        self.call("switch_branch", |_| ())
    }
    fn check_remote(&self, _: &Path, _: &str) -> Result<(), RemoteError> {
        self.call("check_remote", |_| ())
    }
    fn changed_paths(&self, _: &Path) -> Result<Vec<PathBuf>, RemoteError> {
        self.call("changed_paths", |script| script.changed.clone())
    }
    fn stage_all(&self, _: &Path) -> Result<(), RemoteError> {
        self.call("stage_all", |_| ())
    }
    fn staged_paths(&self, _: &Path) -> Result<Vec<PathBuf>, RemoteError> {
        self.call("staged_paths", |script| script.changed.clone())
    }
    fn commit(&self, _: &Path, _: &str, _: Option<&GitAuthor>) -> Result<bool, RemoteError> {
        self.call("commit", |_| true)
    }
    fn head(&self, _: &Path) -> Result<String, RemoteError> {
        self.call("head", |_| "0".into())
    }
    fn fetch(&self, _: &Path, _: &str) -> Result<(), RemoteError> {
        self.call("fetch", |_| ())
    }
    fn has_remote_branch(&self, _: &Path, _: &str) -> Result<bool, RemoteError> {
        self.call("has_remote_branch", |script| script.remote_branch.is_some())
    }
    fn merge(&self, _: &Path, _: &str, _: Option<&GitAuthor>) -> Result<MergeOutcome, RemoteError> {
        self.call("merge", |_| MergeOutcome::Merged)
    }
    fn merge_stage(&self, _: &Path, _: u8, _: &Path) -> Result<Option<Vec<u8>>, RemoteError> {
        self.call("merge_stage", |_| None)
    }
    fn merge_source_subject(&self, _: &Path) -> Result<Option<String>, RemoteError> {
        self.call("merge_source_subject", |_| None)
    }
    fn finish_merge(&self, _: &Path, _: Option<&GitAuthor>) -> Result<(), RemoteError> {
        self.call("finish_merge", |_| ())
    }
    fn abort_merge(&self, _: &Path) -> Result<(), RemoteError> {
        self.call("abort_merge", |_| ())
    }
    fn changed_since(&self, _: &Path, _: &str) -> Result<Vec<PathBuf>, RemoteError> {
        self.call("changed_since", |_| Vec::new())
    }
    fn push(&self, _: &Path, _: &str) -> Result<PushOutcome, RemoteError> {
        self.call("push", |script| {
            if script.push_rejections > 0 {
                script.push_rejections -= 1;
                PushOutcome::Rejected
            } else {
                PushOutcome::Pushed
            }
        })
    }
    fn ahead_behind(&self, _: &Path, _: &str) -> Result<(u32, u32), RemoteError> {
        self.call("ahead_behind", |script| {
            script.remote_branch.unwrap_or_default()
        })
    }
}
