//! Process-backed adapter for the `wiki::VaultRemote` port.

#[cfg(test)]
mod history_tests;
mod process;
mod remote;
mod ssh;
#[cfg(test)]
mod tests;

use process::GitProcess;
use std::{path::PathBuf, time::Duration};

pub(crate) use remote::{HistoryCheck, ProcessGitRemote};
pub(crate) use ssh::{GitAuth, SharedGitAuth};

pub(crate) const COMMAND_TIMEOUT: Duration = Duration::from_secs(60);

impl ProcessGitRemote {
    /// The deploy key for enabled sync settings; system git credentials otherwise.
    pub(crate) fn auth_for(config: &crate::config::WikiSyncConfig) -> GitAuth {
        if config.enabled {
            let (key, known_hosts) = config.ssh_paths();
            GitAuth::SshKey { key, known_hosts }
        } else {
            GitAuth::System
        }
    }

    /// An adapter that follows `auth` as sync settings change it.
    pub(crate) fn shared(auth: SharedGitAuth) -> Self {
        Self::with_shared_auth(
            ssh::find_git(std::env::var_os("PATH").as_deref()),
            auth,
            COMMAND_TIMEOUT,
        )
    }

    /// Looks `git` up on `PATH`; without it every operation reports `GitMissing`.
    #[cfg(test)]
    pub(crate) fn new(auth: GitAuth, command_timeout: Duration) -> Self {
        Self::with_git_path(
            ssh::find_git(std::env::var_os("PATH").as_deref()),
            auth,
            command_timeout,
        )
    }

    #[cfg(test)]
    pub(crate) fn with_git_path(
        git_path: Option<PathBuf>,
        auth: GitAuth,
        command_timeout: Duration,
    ) -> Self {
        Self::with_shared_auth(
            git_path,
            std::sync::Arc::new(std::sync::RwLock::new(auth)),
            command_timeout,
        )
    }

    fn with_shared_auth(
        git_path: Option<PathBuf>,
        auth: SharedGitAuth,
        command_timeout: Duration,
    ) -> Self {
        Self {
            process: GitProcess {
                git_path,
                auth,
                command_timeout,
            },
        }
    }
}
