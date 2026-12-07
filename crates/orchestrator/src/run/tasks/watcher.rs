//! One watcher per unfinished Task: follows the session feed, projects progress onto the Task
//! and settles it when its run ends.
use super::core::{TaskCore, lock};
use crate::store::{ProgressUpdate, settle_sql};
use crate::task::{Task, TaskEvent, TaskStatus};
use crate::types::RunStatus;
use crate::{ExecutionEvent, FeedItem};
use std::sync::Arc;

impl TaskCore {
    /// Makes sure exactly one watcher follows `task`.
    pub(crate) fn ensure_watcher(self: &Arc<Self>, task: Task) {
        let mut watchers = lock(&self.watchers);
        watchers.retain(|_, handle| !handle.is_finished());
        if watchers.contains_key(&task.id) {
            return;
        }
        let task_id = task.id.clone();
        let core = Arc::clone(self);
        let key = task_id.clone();
        let handle = tokio::spawn(async move {
            core.watch(task_id.clone()).await;
            lock(&core.watchers).remove(&task_id);
        });
        watchers.insert(key, handle);
    }

    /// `true` when the Task is finished (or gone) and the watcher can stop.
    async fn settle_latest(self: &Arc<Self>, task_id: &str) -> bool {
        match self.store().get_task_unscoped(task_id).await {
            Ok(Some(latest)) => {
                latest.status.is_terminal() || self.settle_or_advance(&latest).await == Ok(true)
            }
            Ok(None) => true,
            Err(_) => false,
        }
    }

    async fn watch(self: &Arc<Self>, task_id: String) {
        let refresh = self.env.runtime.snapshot_refresh;
        loop {
            if self.is_closing() {
                return;
            }
            let Ok(Some(task)) = self.store().get_task_unscoped(&task_id).await else {
                return;
            };
            // Subscribe before reading state so no terminal event can slip through.
            let mut sub = self.env.emitter.feed().subscribe(&task.active_session_id);
            if self.settle_latest(&task_id).await {
                return;
            }
            let mut tick = tokio::time::interval(refresh);
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            tick.tick().await;
            loop {
                tokio::select! {
                    biased;
                    () = self.env.shutdown.cancelled() => return,
                    item = sub.recv() => match item {
                        Some(FeedItem::Event(event)) => {
                            if self.handle_event(&task, &event).await
                                && self.settle_latest(&task_id).await
                            {
                                return;
                            }
                        }
                        Some(_) => break,
                        None if self.is_closing() => return,
                        None => break,
                    },
                    _ = tick.tick() => {
                        if self.settle_latest(&task_id).await {
                            return;
                        }
                    }
                }
            }
            // A lagging subscription (or a feed that closed under us) starts over.
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    }

    async fn progress(&self, task: &Task, update: ProgressUpdate<'_>) {
        let current = self
            .store()
            .clear_task_waiting(
                &task.id,
                update.progress_summary.unwrap_or("Running..."),
                self.now_ms(),
            )
            .await;
        // An event still queued from a cancelled turn must not bring a finished Task back.
        if matches!(&current, Ok(Some(latest)) if latest.status.is_terminal()) {
            return;
        }
        let _ = self
            .store()
            .update_task_progress(&task.id, update, self.now_ms())
            .await;
        self.emit_progress(
            task,
            TaskStatus::Running,
            update.active_subagent,
            update.active_tool,
            update.progress_summary,
        );
    }

    /// Projects one execution event. `true` when it ends the Task's own run.
    async fn handle_event(&self, task: &Task, event: &ExecutionEvent) -> bool {
        if self.env.emitter.feed().has_task_subscribers() {
            self.emit(TaskEvent::Execution {
                task_id: task.id.clone(),
                owner_id: task.owner_id.clone(),
                workspace_id: task.workspace_id.clone(),
                event: event.clone(),
            });
        }
        let text = |key: &str| event.payload.get(key).and_then(|v| v.as_str());
        match event.event_type.as_str() {
            "run.started" => {
                self.resumed_run_started(&task.id).await;
                false
            }
            "message.committed" => {
                if let Some(text) = text("text").map(str::trim).filter(|t| !t.is_empty()) {
                    self.progress(task, ProgressUpdate::summary(text)).await;
                }
                false
            }
            "tool.started" => {
                let tool = text("tool_name").unwrap_or("tool");
                let args = event.payload.get("arguments");
                let subagent = (tool == "subagent")
                    .then(|| args.and_then(|a| a.get("agent")).and_then(|v| v.as_str()))
                    .flatten();
                let summary = match subagent {
                    Some(agent) => {
                        let desc = args
                            .and_then(|a| a.get("description"))
                            .and_then(|v| v.as_str())
                            .unwrap_or("working");
                        format!("Subagent '{agent}': {desc}")
                    }
                    None => format!("Running tool '{tool}'..."),
                };
                self.progress(
                    task,
                    ProgressUpdate {
                        active_subagent: subagent,
                        active_tool: Some(tool),
                        progress_summary: Some(&summary),
                    },
                )
                .await;
                false
            }
            "tool.progress" => {
                if let Some(message) = text("message") {
                    self.progress(task, ProgressUpdate::summary(message)).await;
                }
                false
            }
            "tool.completed" => {
                let summary = format!("Completed tool '{}'", text("tool_name").unwrap_or("tool"));
                self.progress(task, ProgressUpdate::summary(&summary)).await;
                false
            }
            "run.waiting" => {
                let reason = text("reason").or_else(|| text("error_code"));
                let next_at = event
                    .payload
                    .get("next_attempt_at")
                    .and_then(|v| v.as_i64());
                let _ = self
                    .project_waiting(task, reason, next_at, (text("error_code"), None))
                    .await;
                event.session_id == task.active_session_id
            }
            "run.completed" | "run.failed" | "run.cancelled" | "run.interrupted" => {
                event.session_id == task.active_session_id
            }
            _ => false,
        }
    }

    /// A waiting Task whose run just started again is running again. Settling ahead of message
    /// and tool events still queued in the subscription is avoided by only reading the status.
    async fn resumed_run_started(&self, task_id: &str) {
        let Ok(Some(current)) = self.store().get_task_unscoped(task_id).await else {
            return;
        };
        let (Some(turn_id), TaskStatus::Waiting) =
            (current.latest_turn_id.as_deref(), current.status)
        else {
            return;
        };
        let caller = Self::caller_of(&current);
        let result = settle_sql(
            self.store()
                .result(&caller, &current.active_session_id, turn_id),
        )
        .await;
        if matches!(result, Ok(r) if r.status == RunStatus::Running) {
            let _ = self
                .leave_waiting(&current, "Running resumed turn...")
                .await;
        }
    }
}
