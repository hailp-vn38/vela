//! Auto-flow ingest of the Wiki (spec D9): a loop that turns every new source in `sources/` into
//! its own Task for `wiki_ingestor`, one at a time, has `wiki_reviewer` check each ingested source
//! (`review`), then runs one `wiki_curator` Task to synthesise and lint once the queue is empty.
//!
//! The vault and the Task history are the only record of progress: attempts are counted from
//! Tasks, and what is pending comes from the wiki's lint. Reviews keep their state in the database.
//! Only the lint signature of the last
//! synthesis lives in memory.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use orchestrator::Orchestrator;
use tokio::sync::Notify;
use tokio::task::JoinHandle;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use wiki::Wiki;

pub(crate) mod attempts;
mod cycle;
pub(crate) use crate::database::autoflow_ledger as ledger;
mod plan;
mod prompt;
pub(crate) mod review;
mod signature;
mod watch;

use crate::database::wiki_reviews::WikiReviews;
use crate::services::notification_hub::NotificationHub;
use ledger::CollectionLedger;
pub(crate) use prompt::ingest_request;

#[cfg(test)]
mod ledger_tests;
#[cfg(test)]
mod tests;

/// Period of the `sources/` scan, and of the loop's own check when nothing wakes it.
pub(crate) const SOURCES_POLL_INTERVAL: Duration = Duration::from_secs(30);
/// `sources/` must stay unchanged this long before copied files are ingested.
pub(crate) const SOURCES_SETTLE: Duration = Duration::from_secs(30);
/// Failed attempts after which a source is quarantined.
pub(crate) const MAX_SOURCE_ATTEMPTS: usize = 3;
/// Same-topic sources already ingested that the ingest prompt lists.
pub(crate) const RECENT_INGESTED_CONTEXT: usize = 10;
/// Wait after a provider fault before the loop tries again.
pub(crate) const PROVIDER_RETRY_DELAY: Duration = Duration::from_secs(30 * 60);

pub(crate) type FlowError = Box<dyn std::error::Error + Send + Sync>;

/// State the loop shares with the places that feed it: the `sources/` watcher and the tools that
/// save a source.
pub(crate) struct Shared {
    notify: Arc<Notify>,
    inner: Mutex<SharedInner>,
    /// Where reviews that need a person are announced; set once the server has it.
    hub: OnceLock<Arc<NotificationHub>>,
}

#[derive(Default)]
struct SharedInner {
    last_change: Option<Instant>,
    tool_saved: BTreeSet<String>,
}

/// What the loop knows about the copy state of `sources/`.
pub(super) struct Settle {
    /// Time left until `sources/` has been quiet for `SOURCES_SETTLE`; `None` when settled.
    pub remaining: Option<Duration>,
    /// Paths a tool saved: they do not wait.
    pub tool_saved: BTreeSet<String>,
}

impl Shared {
    pub(crate) fn new(notify: Arc<Notify>) -> Arc<Self> {
        Arc::new(Self {
            notify,
            inner: Mutex::new(SharedInner::default()),
            hub: OnceLock::new(),
        })
    }

    fn inner(&self) -> MutexGuard<'_, SharedInner> {
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// `sources/` changed on disk: copying may still be going on.
    pub(crate) fn sources_changed(&self) {
        self.inner().last_change = Some(Instant::now());
        self.notify.notify_one();
    }

    /// A tool wrote `path` (`sources/...`): it is complete, so it skips the settle wait.
    pub(crate) fn source_saved(&self, path: &str) {
        self.inner().tool_saved.insert(path.to_owned());
        self.notify.notify_one();
    }

    pub(super) fn settle(&self) -> Settle {
        let inner = self.inner();
        let remaining = inner.last_change.and_then(|changed| {
            SOURCES_SETTLE.checked_sub(Instant::now().saturating_duration_since(changed))
        });
        Settle {
            remaining: remaining.filter(|left| !left.is_zero()),
            tool_saved: inner.tool_saved.clone(),
        }
    }

    pub(super) fn forget_saved(&self, path: &str) {
        self.inner().tool_saved.remove(path);
    }

    /// Drops saved paths that are no longer pending (ingested elsewhere or deleted).
    pub(super) fn retain_saved(&self, pending: impl Fn(&str) -> bool) {
        self.inner().tool_saved.retain(|path| pending(path));
    }
}

/// Everything the loop and the Admin views need.
#[derive(Clone)]
pub(crate) struct AutoFlow {
    pub orchestrator: Arc<Orchestrator>,
    pub wiki: Wiki,
    pub ledger: CollectionLedger,
    pub reviews: WikiReviews,
    pub shared: Arc<Shared>,
    pub vault_dir: PathBuf,
    /// Scan `sources/` for hand-copied files. Off where a test drives `Shared` itself.
    pub watch_sources: bool,
}

/// Runs the loop until [`AutoFlowHandle::shutdown`].
#[derive(Clone)]
pub(crate) struct AutoFlowHandle {
    flow: AutoFlow,
    cancel: CancellationToken,
    join: Arc<Mutex<Vec<JoinHandle<()>>>>,
}

impl AutoFlow {
    pub(crate) fn spawn(self) -> AutoFlowHandle {
        let cancel = CancellationToken::new();
        let mut tasks = Vec::new();
        if self.watch_sources {
            tasks.push(watch::spawn(
                self.vault_dir.clone(),
                self.wiki.clone(),
                Arc::clone(&self.shared),
                cancel.clone(),
            ));
        }
        tasks.push(tokio::spawn(cycle::run(self.clone(), cancel.clone())));
        AutoFlowHandle {
            flow: self,
            cancel,
            join: Arc::new(Mutex::new(tasks)),
        }
    }
}

impl AutoFlowHandle {
    /// Sources that failed too often and are skipped until edited or released.
    pub(crate) async fn quarantined_sources(&self) -> Result<Vec<String>, FlowError> {
        attempts::quarantined_sources(&self.flow).await
    }

    /// Puts a quarantined source back in the queue. `false`: it was not quarantined.
    pub(crate) async fn release(&self, source_rel_path: &str) -> Result<bool, FlowError> {
        attempts::release(&self.flow, source_rel_path).await
    }

    /// Announces reviews that need a person through `hub`.
    pub(crate) fn notify_through(&self, hub: Arc<NotificationHub>) {
        let _ = self.flow.shared.hub.set(hub);
        self.flow.shared.notify.notify_one();
    }

    /// An operator started an ingest of `source_rel_path`: review it afresh afterwards.
    pub(crate) async fn expect_review(&self, source_rel_path: &str) -> Result<(), FlowError> {
        review::queue(&self.flow, source_rel_path, true).await
    }

    pub(crate) fn reviews(&self) -> &WikiReviews {
        &self.flow.reviews
    }

    /// Sends a review that needs a person back to be repaired. `false`: it did not need one.
    pub(crate) async fn reject_review(&self, source_rel_path: &str) -> Result<bool, FlowError> {
        let rejected = self.flow.reviews.reject(source_rel_path).await?;
        self.flow.shared.notify.notify_one();
        Ok(rejected)
    }

    /// Stops the loop (cancelling a wait on a Task, not the Task) and waits for it to end.
    pub(crate) async fn shutdown(&self) {
        self.cancel.cancel();
        let tasks = std::mem::take(&mut *self.join.lock().unwrap_or_else(|p| p.into_inner()));
        for task in tasks {
            let _ = task.await;
        }
    }
}
