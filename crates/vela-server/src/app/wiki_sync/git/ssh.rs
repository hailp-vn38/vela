//! Headless git invocation: SSH environment and `git` binary lookup.

use std::{
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, RwLock},
};

/// How git authenticates to the remote.
#[derive(Debug, Clone)]
pub(crate) enum GitAuth {
    System,
    SshKey { key: PathBuf, known_hosts: PathBuf },
}

/// The auth every git process of the vault reads at spawn, so sync settings can switch it.
pub(crate) type SharedGitAuth = Arc<RwLock<GitAuth>>;

fn shell_quote(path: &Path) -> String {
    format!("'{}'", path.display().to_string().replace('\'', "'\\''"))
}

pub(super) fn ssh_command(key: &Path, known_hosts: &Path) -> String {
    format!(
        "ssh -i {} -o IdentitiesOnly=yes -o UserKnownHostsFile={} -o StrictHostKeyChecking=yes -o BatchMode=yes",
        shell_quote(key),
        shell_quote(known_hosts)
    )
}

/// `(GIT_SSH_COMMAND, GIT_CONFIG_GLOBAL, GIT_CONFIG_NOSYSTEM)`; global git
/// configuration is disabled for a deploy key so no ambient credential helper runs.
pub(super) fn ssh_environment(auth: &GitAuth) -> Option<(String, &'static str, &'static str)> {
    match auth {
        GitAuth::System => None,
        GitAuth::SshKey { key, known_hosts } => {
            Some((ssh_command(key, known_hosts), "/dev/null", "1"))
        }
    }
}

pub(super) fn find_git(search_path: Option<&OsStr>) -> Option<PathBuf> {
    let path = search_path?;
    std::env::split_paths(path)
        .map(|directory| directory.join("git"))
        .find(|candidate| is_executable(candidate))
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path)
        .map(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    path.is_file()
}
