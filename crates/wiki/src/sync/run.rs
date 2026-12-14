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

/// Push attempts before a rejection is reported; each retry fetches and merges again.
const PUSH_ATTEMPTS: usize = 3;

impl WikiSync<'_> {
    pub fn run(&self) -> Result<SyncReport, SyncError> {
        self.run_with(|| Ok(()))
    }

    /// `run`, calling `hold_writers` before a merge rewrites vault files. The
    /// host returns a guard that keeps its own multi-step writers out until
    /// the merge is done; it is not called when there is nothing to merge.
    pub fn run_with<G>(
        &self,
        hold_writers: impl Fn() -> Result<G, SyncError>,
    ) -> Result<SyncReport, SyncError> {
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
        let was_conflicted = matches!(state.status(), SyncStatus::Conflicted { .. });
        state.set_status(SyncStatus::Syncing);
        match self.run_once(remote.as_ref(), &config, &hold_writers) {
            Ok((report, ahead, behind)) => {
                // Vectors for merged pages, after every lock is released.
                if !report.pulled.is_empty()
                    && let Err(error) = self.maintain.embed_pending()
                {
                    tracing::warn!(%error, "embedding pages merged by sync failed");
                }
                // Copies appear only through a merge; walk the vault only then,
                // or to see whether earlier copies were resolved.
                let copies = if was_conflicted
                    || !report.conflicts.is_empty()
                    || report
                        .pulled
                        .iter()
                        .any(|path| path.contains(" (conflict "))
                {
                    self.existing_conflict_copies()
                } else {
                    Vec::new()
                };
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

    fn run_once<G>(
        &self,
        remote: &dyn VaultRemote,
        config: &SyncConfig,
        hold_writers: &impl Fn() -> Result<G, SyncError>,
    ) -> Result<(SyncReport, u32, u32), SyncError> {
        let root = self.vault.root();
        let pass = Pass {
            remote,
            root,
            config,
        };
        let mut report = SyncReport::default();
        let origins = self.change_origins();
        for _ in 0..PUSH_ATTEMPTS {
            let mut committed = {
                let _gate = self.vault.lock_writes()?;
                self.commit_local(&pass, &origins)?
            };
            // Network without the write gate; writers keep going meanwhile.
            let fetched = pass.fetch()?;
            let behind = fetched.map_or(0, |(_, behind)| behind);
            let writers = if behind > 0 {
                Some(hold_writers()?)
            } else {
                None
            };
            let pulled = if behind > 0 {
                let _gate = self.vault.lock_writes()?;
                // Writes made during the fetch would block the merge.
                committed += self.commit_local(&pass, &origins)?;
                let (pulled, copies) = pass.merge()?;
                report.conflicts.extend(copies);
                pulled
            } else {
                Vec::new()
            };
            report.committed += committed;
            let index_committed = self.refresh_after_merge(remote, &pass, &pulled)?;
            drop(writers);
            report.pulled.extend(pulled);
            // `None`: the remote lacks the branch, so the first push creates it.
            let ahead = fetched.map_or(1, |(ahead, _)| ahead);
            if ahead == 0 && committed == 0 && !index_committed {
                return Ok(self.finish(report, 0));
            }
            if let PushOutcome::Pushed = remote.push(root, &config.branch)? {
                report.pushed = true;
                return Ok(self.finish(report, 0));
            }
        }
        Err(SyncError::Git("push rejected after retry".into()))
    }

    /// Announce merged pages as external changes; after a merge or push HEAD
    /// is level with the remote except for `ahead`.
    fn finish(&self, report: SyncReport, ahead: u32) -> (SyncReport, u32, u32) {
        let _ = self.vault.notice_external(&report.pulled);
        (report, ahead, 0)
    }

    /// Commit every local change; the caller holds the write gate.
    fn commit_local(&self, pass: &Pass<'_>, origins: &str) -> Result<usize, SyncError> {
        let (remote, root) = (pass.remote, pass.root);
        let changed = remote.changed_paths(root)?;
        if changed.is_empty() {
            return Ok(0);
        }
        for relative in &changed {
            if let Ok(metadata) = std::fs::symlink_metadata(root.join(relative))
                && metadata.file_type().is_file()
                && metadata.len() > pass.config.max_file_bytes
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
            remote.commit(root, &pass.commit_message(staged, origins), pass.author())?;
        }
        Ok(staged)
    }

    /// A merge keeps the local `wiki/index.md`: reindex the merged pages,
    /// rebuild it when they affect it, and commit it. Embedding waits until
    /// the pass is over. Returns whether a commit was made.
    fn refresh_after_merge(
        &self,
        remote: &dyn VaultRemote,
        pass: &Pass<'_>,
        merged: &[String],
    ) -> Result<bool, SyncError> {
        if merged.is_empty() {
            return Ok(false);
        }
        self.maintain
            .refresh_paths(merged)
            .map_err(|error| SyncError::Git(error.to_string()))?;
        let root = self.vault.root();
        let _gate = self.vault.lock_writes()?;
        remote.stage_all(root)?;
        if remote.staged_paths(root)?.is_empty() {
            return Ok(false);
        }
        Ok(remote.commit(root, &pass.commit_message(1, "sync"), pass.author())?)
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
