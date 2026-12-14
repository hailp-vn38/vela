use crate::app::{AppState, KnowledgeWriteGate};
use crate::services::task_flow::wiki_agents::is_wiki_task;
use orchestrator::{Orchestrator, ScopeFilter, TaskFilter};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant, SystemTime},
};
use tokio::sync::broadcast;
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};
use wiki::{DeferReason, DisabledReason, SyncError, SyncReport, SyncStatus, Wiki};

pub(crate) mod git;

const INGEST_RETRY: Duration = Duration::from_secs(30);
const INGEST_MAX_WAIT: Duration = Duration::from_secs(10 * 60);

/// Why `sync_now` did not produce a report.
#[derive(Debug, thiserror::Error)]
pub(crate) enum SyncRunError {
    #[error("a Wiki vault sync is already running")]
    InProgress,
    #[error("Wiki vault sync cancelled during shutdown")]
    ShuttingDown,
    #[error(transparent)]
    Sync(#[from] SyncError),
}

/// Clears the in-progress flag when a sync run ends.
pub(crate) struct RunGuard<'a>(&'a AtomicBool);

impl Drop for RunGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

pub(crate) struct WikiSyncService {
    wiki: Wiki,
    write_gate: Arc<KnowledgeWriteGate>,
    orchestrator: Option<Arc<Orchestrator>>,
    stopping: CancellationToken,
    command_timeout: Duration,
    status: Mutex<SyncStatus>,
    status_events: broadcast::Sender<SyncStatus>,
    sync_in_progress: AtomicBool,
}

impl WikiSyncService {
    pub(crate) fn new(
        wiki: Wiki,
        write_gate: Arc<KnowledgeWriteGate>,
        orchestrator: Option<Arc<Orchestrator>>,
        stopping: CancellationToken,
        command_timeout: Duration,
    ) -> Arc<Self> {
        let (status_events, _) = broadcast::channel(32);
        let initial_status = safe_status(wiki.sync().status());
        Arc::new(Self {
            wiki,
            status: Mutex::new(initial_status),
            write_gate,
            orchestrator,
            stopping,
            command_timeout,
            status_events,
            sync_in_progress: AtomicBool::new(false),
        })
    }

    pub(crate) fn status(&self) -> SyncStatus {
        self.status
            .lock()
            .map(|status| status.clone())
            .unwrap_or_else(|_| safe_status(self.wiki.sync().status()))
    }

    // Admin SSE consumes this in the follow-on sync-status ticket.
    #[allow(dead_code)]
    pub(crate) fn subscribe(&self) -> broadcast::Receiver<SyncStatus> {
        self.status_events.subscribe()
    }

    pub(crate) fn publish(&self, status: SyncStatus) {
        let status = safe_status(status);
        if let Ok(mut current) = self.status.lock() {
            *current = status.clone();
        }
        let _ = self.status_events.send(status);
    }

    fn claim_sync_slot(&self) -> Option<RunGuard<'_>> {
        self.sync_in_progress
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .ok()
            .map(|_| RunGuard(&self.sync_in_progress))
    }

    /// Hold the run slot as a sync in progress would, until the guard drops.
    #[cfg(test)]
    pub(crate) fn claim_sync_slot_for_test(&self) -> RunGuard<'_> {
        self.claim_sync_slot()
            .expect("no sync is running when a test claims the slot")
    }

    pub(crate) async fn sync_now(self: &Arc<Self>) -> Result<SyncReport, SyncRunError> {
        let Some(_run_guard) = self.claim_sync_slot() else {
            return Err(SyncRunError::InProgress);
        };
        let service = Arc::clone(self);
        let idle = wait_for_ingest_idle(
            || service.ingest_job_running(),
            service.stopping.clone(),
            INGEST_RETRY,
            INGEST_MAX_WAIT,
            |retry_at| {
                service.publish(SyncStatus::Deferred {
                    reason: DeferReason::IngestRunning,
                    retry_at,
                });
            },
        )
        .await;
        if !idle {
            return Err(SyncRunError::ShuttingDown);
        }

        self.publish(self.wiki.sync().status());
        let wiki = self.wiki.clone();
        let gate = Arc::clone(&self.write_gate);
        let timeout = self.command_timeout;
        let runtime = tokio::runtime::Handle::current();
        // Knowledge writers are held out only while a merge rewrites vault files.
        let result = tokio::task::spawn_blocking(move || {
            wiki.sync().run_with(|| {
                runtime
                    .block_on(tokio::time::timeout(timeout, gate.write()))
                    .map_err(|_| SyncError::Timeout {
                        command: "waiting for Wiki vault write lock".into(),
                    })
            })
        })
        .await
        .map_err(|error| SyncError::Git(format!("sync worker failed: {error}")))?;
        result.map_err(|error| {
            self.publish(self.wiki.sync().status());
            error.into()
        })
    }

    /// Runs the whole sync in a detached task, so the write gate and the in-progress flag stay
    /// held until git finishes even if the caller (e.g. an HTTP handler) is cancelled.
    pub(crate) async fn sync_now_detached(self: &Arc<Self>) -> Result<SyncReport, SyncRunError> {
        let service = Arc::clone(self);
        tokio::spawn(async move { service.sync_now().await })
            .await
            .map_err(|error| SyncError::Git(format!("sync task failed: {error}")))?
    }

    pub(crate) fn is_sync_in_progress(&self) -> bool {
        self.sync_in_progress.load(Ordering::Acquire)
    }

    async fn ingest_job_running(&self) -> Option<bool> {
        let Some(orchestrator) = &self.orchestrator else {
            return Some(false);
        };
        let mut filter = TaskFilter {
            active_only: true,
            scope: ScopeFilter::Any,
            ..Default::default()
        };
        loop {
            match orchestrator.tasks().list(&filter).await {
                Ok(page) => {
                    if page.items.iter().any(is_wiki_task) {
                        return Some(true);
                    }
                    match page.next_cursor {
                        Some(cursor) => filter.cursor = Some(cursor),
                        None => return Some(false),
                    }
                }
                Err(error) => {
                    warn!(error = %error, "could not inspect active Wiki ingest tasks before sync");
                    return None;
                }
            }
        }
    }

    fn forward_status_events(self: &Arc<Self>) {
        let mut source = self.wiki.sync().subscribe();
        let service = Arc::clone(self);
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = service.stopping.cancelled() => break,
                    event = source.recv() => match event {
                        Ok(status) => service.publish(status),
                        Err(broadcast::error::RecvError::Lagged(count)) => {
                            warn!(count, "Wiki sync status subscriber lagged");
                        }
                        Err(broadcast::error::RecvError::Closed) => break,
                    }
                }
            }
        });
    }

    fn start_scheduler(self: &Arc<Self>, debounce: Duration, interval: Duration) {
        self.forward_status_events();
        if !self.wiki.is_writable()
            || matches!(
                self.wiki.sync().status(),
                SyncStatus::Disabled {
                    reason: DisabledReason::NoGit
                        | DisabledReason::ReadOnly
                        | DisabledReason::NotConfigured
                }
            )
        {
            info!("Wiki sync scheduler disabled because this process cannot sync the vault");
            return;
        }

        let service = Arc::clone(self);
        // Subscribe before the first sync so writes made during it are heard.
        let mut scheduler = self.wiki.sync().scheduler(debounce, interval);
        tokio::spawn(async move {
            if service.stopping.is_cancelled() {
                return;
            }
            if let Err(error) = service.sync_now().await {
                warn!(%error, "initial Wiki vault sync failed");
            }
            scheduler.synced();
            loop {
                tokio::select! {
                    _ = service.stopping.cancelled() => break,
                    _ = scheduler.due() => {}
                }
                if let Err(error) = service.sync_now().await {
                    warn!(%error, "scheduled Wiki vault sync failed");
                }
                scheduler.synced();
            }
        });
    }
}

fn safe_status(status: SyncStatus) -> SyncStatus {
    match status {
        SyncStatus::Error { kind, .. } => SyncStatus::Error {
            kind,
            message: match kind {
                wiki::SyncErrorKind::Auth => "Authentication failed".into(),
                wiki::SyncErrorKind::Network => "Network operation failed".into(),
                wiki::SyncErrorKind::Timeout => "Git operation timed out".into(),
                wiki::SyncErrorKind::UnsafeRemote => "Remote URL is unsafe".into(),
                wiki::SyncErrorKind::ReadOnly => "Vault is read-only".into(),
                wiki::SyncErrorKind::GitMissing => "Git is unavailable".into(),
                wiki::SyncErrorKind::FileTooLarge => {
                    "A vault file exceeds the configured size limit".into()
                }
                wiki::SyncErrorKind::Vault => "Vault operation failed".into(),
                wiki::SyncErrorKind::Git => "Git operation failed".into(),
            },
        },
        status => status,
    }
}

async fn wait_for_ingest_idle<F, Fut, P>(
    mut is_running: F,
    stopping: CancellationToken,
    retry: Duration,
    max_wait: Duration,
    mut deferred: P,
) -> bool
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Option<bool>>,
    P: FnMut(SystemTime),
{
    let started = Instant::now();
    loop {
        if is_running().await == Some(false) {
            return true;
        }
        if started.elapsed() >= max_wait {
            warn!("Wiki ingest remained active for 10 minutes; syncing anyway");
            return true;
        }
        deferred(SystemTime::now() + retry);
        tokio::select! {
            _ = stopping.cancelled() => return false,
            _ = tokio::time::sleep(retry.min(max_wait.saturating_sub(started.elapsed()))) => {}
        }
    }
}

pub(crate) fn start_if_enabled(state: &AppState) {
    if !state.config.wiki.sync.enabled
        || state
            .wiki_sync_scheduler_started
            .swap(true, Ordering::AcqRel)
    {
        return;
    }
    let state = state.clone();
    tokio::spawn(async move {
        let opener = state.clone();
        let wiki = tokio::task::spawn_blocking(move || opener.get_or_init_wiki())
            .await
            .ok()
            .flatten();
        let Some(wiki) = wiki else {
            warn!("Wiki sync enabled but the Wiki could not be opened");
            return;
        };
        let config = state.config.wiki.sync.to_sync_config();
        let sync_wiki = wiki.clone();
        match tokio::task::spawn_blocking(move || sync_wiki.sync().configure(config)).await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                warn!(kind = ?error.kind(), "Wiki sync configuration failed");
                return;
            }
            Err(error) => {
                warn!(error = %error, "Wiki sync configuration worker failed");
                return;
            }
        }
        let service = WikiSyncService::new(
            wiki,
            Arc::clone(&state.knowledge_write_gate),
            state.orchestrator.clone(),
            state.lifecycle.stopping().clone(),
            git::COMMAND_TIMEOUT,
        );
        let _ = state.wiki_sync_service.set(Arc::clone(&service));
        let config = &state.config.wiki.sync;
        service.start_scheduler(
            Duration::from_secs(config.debounce_sec),
            Duration::from_secs(config.interval_min.saturating_mul(60)),
        );
    });
}

#[cfg(test)]
mod shared_wiki_tests;
#[cfg(test)]
mod tests;
