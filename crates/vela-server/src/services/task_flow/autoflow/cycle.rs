//! The loop: wait for the wiki to be idle and `sources/` to settle, run the next step as a Task,
//! wait for that Task, repeat until nothing is left.

use std::time::Duration;

use orchestrator::{CreateTask, FeedItem, ScopeFilter, Task, TaskFilter, TaskSubscription};
use tokio::time::{Instant, sleep};
use tokio_util::sync::CancellationToken;
use tracing::{debug, warn};

use super::signature::Signature;
use super::{AutoFlow, FlowError, PROVIDER_RETRY_DELAY, SOURCES_POLL_INTERVAL};
use super::{attempts, plan, plan::Step, prompt, review};
use crate::database::wiki_reviews::UNRESOLVED;
use crate::services::task_flow::wiki_agents::is_wiki_task;

/// Fallback check of Task state when no event arrives.
const TASK_POLL: Duration = Duration::from_secs(5);
/// Synthesis Tasks in a row that each changed the vault. A curator that never converges would
/// otherwise run for ever.
const MAX_SYNTHESIS_STAGES_PER_PASS: usize = 16;

/// The source a review or repair Task works on.
enum UnderReview {
    Review(String),
    Repair(String),
}

struct Cycle {
    flow: AutoFlow,
    cancel: CancellationToken,
    last_signature: Option<Signature>,
    /// After a provider fault nothing runs until then.
    hold_until: Option<Instant>,
}

pub(super) async fn run(flow: AutoFlow, cancel: CancellationToken) {
    let mut cycle = Cycle {
        flow,
        cancel,
        last_signature: None,
        hold_until: None,
    };
    loop {
        cycle.pass().await;
        tokio::select! {
            biased;
            () = cycle.cancel.cancelled() => return,
            () = cycle.flow.shared.notify.notified() => {}
            () = sleep(SOURCES_POLL_INTERVAL) => {}
        }
    }
}

impl Cycle {
    /// Runs steps until there is nothing left to do (or the loop is told to stop or hold).
    async fn pass(&mut self) {
        let mut synthesis_stages = 0;
        loop {
            if self.cancel.is_cancelled() {
                return;
            }
            if let Some(until) = self.hold_until {
                if Instant::now() < until {
                    return;
                }
                self.hold_until = None;
                self.last_signature = None;
            }
            if !self.wait_for_wiki_idle().await {
                return;
            }
            let step = match plan::next_step(&self.flow, self.last_signature.as_ref()).await {
                Ok(step) => step,
                Err(error) => {
                    warn!(%error, "auto-flow could not plan the next step");
                    return;
                }
            };
            let mut under_review = None;
            let request = match step {
                Step::Idle => return,
                Step::Settle(remaining) => {
                    tokio::select! {
                        biased;
                        () = self.cancel.cancelled() => return,
                        () = self.flow.shared.notify.notified() => {}
                        () = sleep(remaining) => {}
                    }
                    continue;
                }
                Step::Ingest {
                    path,
                    incomplete,
                    recent_same_topic,
                } => {
                    self.flow.shared.forget_saved(&path);
                    // Queued before the Task exists, so a restart in between cannot skip the review.
                    if let Err(error) = review::queue(&self.flow, &path, false).await {
                        warn!(%error, source = %path, "auto-flow could not queue a review");
                    }
                    prompt::ingest_request(&path, incomplete.as_ref(), &recent_same_topic)
                }
                Step::Review(review) => {
                    let request = prompt::review_request(&review);
                    under_review = Some(UnderReview::Review(review.source_rel_path));
                    request
                }
                Step::Repair(review) => {
                    let request = prompt::repair_request(&review);
                    let path = review.source_rel_path;
                    if let Err(error) = self.flow.reviews.repair_started(&path).await {
                        warn!(%error, source = %path, "auto-flow could not record a repair");
                        return;
                    }
                    under_review = Some(UnderReview::Repair(path));
                    request
                }
                Step::Synthesis {
                    signature,
                    unsynthesized_topics,
                    broken_links,
                    orphans,
                } => {
                    if synthesis_stages >= MAX_SYNTHESIS_STAGES_PER_PASS {
                        return;
                    }
                    synthesis_stages += 1;
                    // Recorded before the Task exists: a failure must not repeat on the same state.
                    self.last_signature = Some(signature);
                    prompt::synthesis_request(&unsynthesized_topics, &broken_links, &orphans)
                }
            };
            let task = self.run_task(request).await;
            if let Some(step) = under_review
                && let Err(error) = self.settle_review(step, task.as_ref()).await
            {
                warn!(%error, "auto-flow could not record the end of a review Task");
                return;
            }
            let Some(task) = task else {
                return;
            };
            if let Err(error) =
                plan::on_wiki(&self.flow.wiki, |wiki| wiki.maintain().refresh()).await
            {
                warn!(%error, "auto-flow could not refresh the wiki after a Task");
            }
            // The next plan reads the lint: a Completed Task whose source is still pending counts
            // as an attempt there (`attempts::count`).
            if attempts::is_provider_fault(task.error_code.as_deref()) {
                warn!(task_id = %task.id, code = ?task.error_code, "auto-flow Task failed on the provider");
                self.hold_until = Some(Instant::now() + PROVIDER_RETRY_DELAY);
            }
        }
    }

    /// Records how a review or repair Task ended. A Task that did not run, for the provider's
    /// fault, leaves everything as it was.
    async fn settle_review(
        &self,
        step: UnderReview,
        task: Option<&Task>,
    ) -> Result<(), sqlx::Error> {
        let did_not_run = match task {
            Some(task) => attempts::is_provider_fault(task.error_code.as_deref()),
            // Stopped while waiting: the Task goes on after the restart.
            None if self.cancel.is_cancelled() => return Ok(()),
            None => true,
        };
        match step {
            UnderReview::Review(path) if !did_not_run => {
                self.flow.reviews.review_ended(&path).await?;
                if let Some(review) = self.flow.reviews.get(&path).await?
                    && review.state == UNRESOLVED
                {
                    warn!(source = %path, repairs = review.repairs, findings = review.findings.len(), "auto-flow left a Wiki review unresolved");
                }
                Ok(())
            }
            UnderReview::Repair(path) if did_not_run => {
                self.flow.reviews.repair_undone(&path).await
            }
            _ => Ok(()),
        }
    }

    /// Creates the Task and waits for it to finish. `None`: it could not be created, or the loop
    /// was stopped while waiting.
    async fn run_task(&self, request: CreateTask) -> Option<Task> {
        let mut events = Some(self.flow.orchestrator.tasks().subscribe_all());
        let task = match self.flow.orchestrator.tasks().create(request).await {
            Ok(task) => task,
            Err(error) => {
                warn!(%error, "auto-flow could not create a Task");
                return None;
            }
        };
        debug!(task_id = %task.id, agent = %task.agent_id, "auto-flow Task created");
        loop {
            match self
                .flow
                .orchestrator
                .tasks()
                .get(&task.id, &ScopeFilter::Any)
                .await
            {
                Ok(current) if current.status.is_terminal() => return Some(current),
                Ok(_) => {}
                Err(error) => {
                    warn!(%error, task_id = %task.id, "auto-flow could not read its Task");
                    return None;
                }
            }
            if !self.nap(&mut events).await {
                return None;
            }
        }
    }

    /// Waits while a wiki Task is unfinished, with no time limit. `false`: stopped or the Task
    /// list is unreadable.
    async fn wait_for_wiki_idle(&self) -> bool {
        let mut events = Some(self.flow.orchestrator.tasks().subscribe_all());
        loop {
            match self.wiki_task_active().await {
                Ok(false) => return true,
                Ok(true) => {}
                Err(error) => {
                    warn!(%error, "auto-flow could not list active Tasks");
                    return false;
                }
            }
            if !self.nap(&mut events).await {
                return false;
            }
        }
    }

    async fn wiki_task_active(&self) -> Result<bool, FlowError> {
        let mut filter = TaskFilter {
            active_only: true,
            scope: ScopeFilter::Any,
            ..Default::default()
        };
        loop {
            let page = self.flow.orchestrator.tasks().list(&filter).await?;
            if page.items.iter().any(is_wiki_task) {
                return Ok(true);
            }
            match page.next_cursor {
                Some(cursor) => filter.cursor = Some(cursor),
                None => return Ok(false),
            }
        }
    }

    /// Sleeps until a Task event or the poll interval. `false`: the loop was stopped.
    async fn nap(&self, events: &mut Option<TaskSubscription>) -> bool {
        let event = async {
            match events {
                Some(subscription) => subscription.recv().await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            biased;
            () = self.cancel.cancelled() => return false,
            item = event => {
                if !matches!(item, Some(FeedItem::Task(_))) {
                    *events = None;
                }
            }
            () = sleep(TASK_POLL) => {}
        }
        true
    }
}
