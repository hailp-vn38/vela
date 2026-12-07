//! `run`: commit local changes, merge the remote, push, report.

use super::merge::collect_conflict_copies;
use super::resolve::Pass;
use super::{
    DisabledReason, PushOutcome, SyncConfig, SyncError, SyncReport, SyncStatus, VaultRemote,
    WikiSync,
};
use crate::vault::{Origin, VaultEvent};
use std::time::SystemTime;
use tokio::sync::broadcast;

impl WikiSync<'_> {
    pub fn run(&self) -> Result<SyncReport, SyncError> {
        let state = self.state;
        let _run = state
            .run_lock
            .lock()
            .map_err(|_| SyncError::Git("sync lock poisoned".into()))?;
        let (Some(remote), Some(config)) = (state.remote.clone(), state.config()) else {
            state.set_status(SyncStatus::Disabled {
                reason: DisabledReason::NotConfigured,
            });
            return Err(SyncError::Git("sync is not configured".into()));
        };
        if !self.vault.is_writable() {
            state.set_status(SyncStatus::Disabled {
                reason: DisabledReason::ReadOnly,
            });
            return Err(SyncError::ReadOnly);
        }
        let root = self.vault.root();
        let has_remote = match &config.remote_url {
            Some(_) => true,
            None => remote.remote_url(root)?.is_some(),
        };
        if !has_remote {
            state.set_status(SyncStatus::Disabled {
                reason: DisabledReason::NotConfigured,
            });
            return Err(SyncError::Git("remote origin is not configured".into()));
        }
        state.set_status(SyncStatus::Syncing);
        match self.run_once(remote.as_ref(), &config) {
            Ok((report, ahead, behind)) => {
                let copies = self.existing_conflict_copies();
                state.set_status(if copies.is_empty() {
                    SyncStatus::Idle {
                        last_sync: Some(SystemTime::now()),
                        ahead,
                        behind,
                    }
                } else {
                    SyncStatus::Conflicted { copies }
                });
                Ok(report)
            }
            Err(error) => {
                state.set_status(SyncStatus::Error {
                    kind: error.kind(),
                    message: error.to_string(),
                });
                Err(error)
            }
        }
    }

    fn run_once(
        &self,
        remote: &dyn VaultRemote,
        config: &SyncConfig,
    ) -> Result<(SyncReport, u32, u32), SyncError> {
        let root = self.vault.root();
        let pass = Pass {
            remote,
            root,
            config,
        };
        let mut report = SyncReport::default();
        let origins = self.change_origins();
        let mut pulled = {
            let _gate = self.vault.lock_writes()?;
            let changed = remote.changed_paths(root)?;
            if !changed.is_empty() {
                for relative in &changed {
                    if let Ok(metadata) = std::fs::symlink_metadata(root.join(relative))
                        && metadata.file_type().is_file()
                        && metadata.len() > config.max_file_bytes
                    {
                        return Err(SyncError::FileTooLarge {
                            path: relative.to_string_lossy().into_owned(),
                            bytes: metadata.len(),
                        });
                    }
                }
                remote.stage_all(root)?;
                let staged = remote.staged_paths(root)?.len();
                if staged > 0 {
                    report.committed = staged;
                    remote.commit(root, &pass.commit_message(staged, &origins), pass.author())?;
                }
            }
            let (pulled, copies) = pass.fetch_merge()?;
            report.conflicts = copies;
            pulled
        };
        self.rebuild_index_after_merge(remote, &pass, !pulled.is_empty())?;
        match remote.push(root, &config.branch)? {
            PushOutcome::Pushed => report.pushed = true,
            PushOutcome::Rejected => {
                let merged_more = {
                    let _gate = self.vault.lock_writes()?;
                    let (more, copies) = pass.fetch_merge()?;
                    report.conflicts.extend(copies);
                    let merged_more = !more.is_empty();
                    pulled.extend(more);
                    merged_more
                };
                self.rebuild_index_after_merge(remote, &pass, merged_more)?;
                match remote.push(root, &config.branch)? {
                    PushOutcome::Pushed => report.pushed = true,
                    PushOutcome::Rejected => {
                        return Err(SyncError::Git("push rejected after retry".into()));
                    }
                }
            }
        }
        // Pages merged from the remote are announced as external changes.
        let _ = self.vault.notice_external(&pulled);
        report.pulled = pulled;
        let (ahead, behind) = remote.ahead_behind(root, &config.branch)?;
        Ok((report, ahead, behind))
    }

    /// A merge keeps the local `wiki/index.md`; rebuild it from all pages and commit it.
    fn rebuild_index_after_merge(
        &self,
        remote: &dyn VaultRemote,
        pass: &Pass<'_>,
        merged: bool,
    ) -> Result<(), SyncError> {
        if !merged {
            return Ok(());
        }
        self.maintain
            .refresh()
            .map_err(|error| SyncError::Git(error.to_string()))?;
        let root = self.vault.root();
        let _gate = self.vault.lock_writes()?;
        remote.stage_all(root)?;
        if !remote.staged_paths(root)?.is_empty() {
            remote.commit(root, &pass.commit_message(1, "sync"), pass.author())?;
        }
        Ok(())
    }

    fn existing_conflict_copies(&self) -> Vec<String> {
        let mut copies = Vec::new();
        for scope_dir in ["sources", "wiki"] {
            collect_conflict_copies(self.vault.root(), scope_dir, &mut copies);
        }
        copies.sort();
        copies.dedup();
        copies
    }

    /// Origins of the changes since the previous commit, for the commit message.
    fn change_origins(&self) -> String {
        let Ok(mut events) = self.state.vault_events.lock() else {
            return "unknown".into();
        };
        let mut origins = std::collections::BTreeSet::new();
        loop {
            match events.try_recv() {
                Ok(VaultEvent::Changed { origin, .. }) => {
                    origins.insert(match origin {
                        Origin::Ui => "ui",
                        Origin::Mcp => "mcp",
                        Origin::Server => "server",
                    });
                }
                Ok(_) => {}
                Err(broadcast::error::TryRecvError::Lagged(_)) => continue,
                Err(_) => break,
            }
        }
        if origins.is_empty() {
            "manual".into()
        } else {
            origins.into_iter().collect::<Vec<_>>().join(", ")
        }
    }
}
