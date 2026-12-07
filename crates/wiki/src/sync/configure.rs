//! `configure` and `refresh_status`: prepare the repository, set the status.

use super::text::{is_unsafe_remote, safe_remote};
use super::{
    DisabledReason, SyncConfig, SyncError, SyncErrorKind, SyncStatus, VaultRemote, WikiSync,
};
use std::fs;
use std::path::Path;

const GITIGNORE: [&str; 6] = [
    ".wiki/",
    ".wiki.lock",
    "*.tmp",
    "*.temp",
    ".obsidian/workspace*.json",
    ".DS_Store",
];

impl WikiSync<'_> {
    pub fn configure(&self, config: SyncConfig) -> Result<(), SyncError> {
        if let Ok(mut stored) = self.state.config.lock() {
            *stored = Some(config.clone());
        }
        let Some(remote) = self.state.remote.clone() else {
            self.state
                .set_status(disabled(DisabledReason::NotConfigured));
            return Ok(());
        };
        if !self.vault.is_writable() {
            self.state.set_status(disabled(DisabledReason::ReadOnly));
            return Ok(());
        }
        if let Some(url) = &config.remote_url
            && is_unsafe_remote(url)
        {
            return Err(SyncError::UnsafeRemote(safe_remote(url)));
        }
        match remote.version() {
            Ok(()) => {}
            Err(error) if error.kind == SyncErrorKind::GitMissing => {
                self.state.set_status(disabled(DisabledReason::NoGit));
                return Ok(());
            }
            Err(error) => return Err(error.into()),
        }
        let root = self.vault.root();
        prepare_repository(remote.as_ref(), root, &config)?;
        let url = match &config.remote_url {
            Some(url) => Some(url.clone()),
            None => remote.remote_url(root)?,
        };
        let Some(url) = url.filter(|url| !url.is_empty()) else {
            self.state
                .set_status(disabled(DisabledReason::NotConfigured));
            return Ok(());
        };
        if is_unsafe_remote(&url) {
            return Err(SyncError::UnsafeRemote(safe_remote(&url)));
        }
        self.state.set_status(SyncStatus::Idle {
            last_sync: None,
            ahead: 0,
            behind: 0,
        });
        match remote.check_remote(root, &config.branch) {
            Ok(()) => Ok(()),
            Err(error) if matches!(error.kind, SyncErrorKind::Auth | SyncErrorKind::Network) => {
                // Stay configured: the host needs the error status and must be
                // able to retry once credentials or network recover.
                self.state.set_status(SyncStatus::Error {
                    kind: error.kind,
                    message: error.to_string(),
                });
                Ok(())
            }
            Err(error) => Err(error.into()),
        }
    }

    /// Re-evaluate lock-dependent status without any network access.
    pub fn refresh_status(&self) -> Result<SyncStatus, SyncError> {
        let status = match (&self.state.remote, self.state.config()) {
            (Some(remote), Some(config)) => {
                if !self.vault.is_writable() {
                    disabled(DisabledReason::ReadOnly)
                } else if remote
                    .version()
                    .is_err_and(|error| error.kind == SyncErrorKind::GitMissing)
                {
                    disabled(DisabledReason::NoGit)
                } else if config.remote_url.is_none()
                    && remote.remote_url(self.vault.root())?.is_none()
                {
                    disabled(DisabledReason::NotConfigured)
                } else {
                    SyncStatus::Idle {
                        last_sync: None,
                        ahead: 0,
                        behind: 0,
                    }
                }
            }
            _ => disabled(DisabledReason::NotConfigured),
        };
        self.state.set_status(status.clone());
        Ok(status)
    }
}

fn disabled(reason: DisabledReason) -> SyncStatus {
    SyncStatus::Disabled { reason }
}

fn prepare_repository(
    remote: &dyn VaultRemote,
    root: &Path,
    config: &SyncConfig,
) -> Result<(), SyncError> {
    // The vault must own its repository: one nested in another work tree
    // would otherwise sync that parent repository.
    if !remote.owns_repository(root).unwrap_or(false) {
        remote.init(root, &config.branch)?;
    }
    ensure_lines(&root.join(".gitignore"), &GITIGNORE)?;
    ensure_lines(&root.join(".gitattributes"), &["wiki/log.md merge=union"])?;
    remote.untrack_local_state(root)?;
    if let Some(url) = &config.remote_url {
        remote.set_remote(root, url)?;
    }
    let current = remote.current_branch(root)?.unwrap_or_default();
    if current != config.branch {
        remote.switch_branch(root, &config.branch)?;
    }
    Ok(())
}

fn ensure_lines(path: &Path, required: &[&str]) -> Result<(), SyncError> {
    let current = match fs::read_to_string(path) {
        Ok(value) => value,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(SyncError::Git(error.to_string())),
    };
    let mut lines: Vec<String> = current.lines().map(ToString::to_string).collect();
    for line in required {
        if !lines.iter().any(|existing| existing.trim() == *line) {
            lines.push((*line).into());
        }
    }
    let next = format!("{}\n", lines.join("\n"));
    if next != current {
        fs::write(path, next).map_err(|error| SyncError::Git(error.to_string()))?;
    }
    Ok(())
}
