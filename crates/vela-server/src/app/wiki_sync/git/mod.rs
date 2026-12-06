//! Process-backed adapter for the `wiki::VaultRemote` port.

mod process;
mod remote;
mod ssh;
#[cfg(test)]
mod tests;

use process::GitProcess;
use std::{path::PathBuf, time::Duration};

pub(crate) use remote::ProcessGitRemote;
pub(crate) use ssh::GitAuth;

pub(crate) const COMMAND_TIMEOUT: Duration = Duration::from_secs(60);

impl ProcessGitRemote {
    /// The adapter for the configured deploy key; system git credentials when sync is off.
    pub(crate) fn from_config(config: &crate::config::WikiSyncConfig) -> Self {
        let auth = if config.enabled {
            let (key, known_hosts) = config.ssh_paths();
            GitAuth::SshKey { key, known_hosts }
        } else {
            GitAuth::System
        };
        Self::new(auth, COMMAND_TIMEOUT)
    }

    /// Looks `git` up on `PATH`; without it every operation reports `GitMissing`.
    pub(crate) fn new(auth: GitAuth, command_timeout: Duration) -> Self {
        Self::with_git_path(
            ssh::find_git(std::env::var_os("PATH").as_deref()),
            auth,
            command_timeout,
        )
    }

    pub(crate) fn with_git_path(
        git_path: Option<PathBuf>,
        auth: GitAuth,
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
