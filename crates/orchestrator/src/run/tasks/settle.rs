//! Bringing a Task row in line with the run of its latest turn.
use super::core::TaskCore;
use crate::store::{TerminalUpdate, settle_sql};
use crate::task::{Task, TaskEvent, TaskStatus};
use crate::types::RunStatus;
use crate::{CODE_BUDGET_EXHAUSTED, CODE_STEP_LIMIT_REACHED, OrchestratorError};
use std::sync::Arc;

impl TaskCore {
    /// Writes the waiting state onto the Task and announces it. A finished Task is left alone.
    pub(super) async fn project_waiting(
        &self,
        task: &Task,
        wait_reason: Option<&str>,
        next_attempt_at: Option<i64>,
        error: (Option<&str>, Option<&str>),
    ) -> Result<(), OrchestratorError> {
        let summary = match (wait_reason, next_attempt_at) {
            (Some(reason), Some(at)) => format!("Waiting ({reason}), retry at {at}"),
            (Some(reason), None) => format!("Waiting for user action ({reason})"),
            _ => "Waiting...".to_owned(),
        };
        let updated = self
            .store()
            .mark_task_waiting(
                &task.id,
                wait_reason,
                next_attempt_at,
                &summary,
                error,
                self.now_ms(),
            )
            .await?;
        if updated.is_some_and(|t| t.status == TaskStatus::Waiting) {
            self.emit_progress(task, TaskStatus::Waiting, None, None, Some(&summary));
        }
        Ok(())
    }

    /// Reads the result of the Task's latest turn and moves the Task forward: waiting, the next
    /// queued followup, or a terminal status. `true` once the Task is finished.
    pub(super) async fn settle_or_advance(
        self: &Arc<Self>,
        task: &Task,
    ) -> Result<bool, OrchestratorError> {
        let caller = Self::caller_of(task);
        let session = task.active_session_id.as_str();
        let Some(turn_id) = task.latest_turn_id.as_deref() else {
            self.start_next_followup(task, "Starting queued turn...")
                .await?;
            return Ok(false);
        };
        let res = settle_sql(self.store().result(&caller, session, turn_id)).await?;
        if res.status == RunStatus::Running {
            // The root stays `running` while a child waits: keep the reason, schedule and resume.
            if let Some(child) = settle_sql(self.store().waiting_descendant(session)).await? {
                let unchanged = task.status == TaskStatus::Waiting
                    && task.wait_reason == child.retry_reason
                    && task.next_attempt_at == child.next_attempt_at;
                if !unchanged {
                    self.project_waiting(
                        task,
                        child.retry_reason.as_deref(),
                        child.next_attempt_at,
                        (child.error_code.as_deref(), child.error_message.as_deref()),
                    )
                    .await?;
                }
                return Ok(false);
            }
            if task.status == TaskStatus::Waiting {
                self.leave_waiting(task, "Running resumed turn...").await?;
            }
            return Ok(false);
        }
        if !res.status.is_terminal() {
            let wait_reason = res
                .retry_reason
                .as_deref()
                .or_else(|| res.error.as_ref().map(|e| e.code.as_str()));
            let error = (
                res.error.as_ref().map(|e| e.code.as_str()),
                res.error.as_ref().map(|e| e.message.as_str()),
            );
            self.project_waiting(task, wait_reason, res.next_attempt_at, error)
                .await?;
            return Ok(false);
        }

        let stop_code = res
            .error
            .as_ref()
            .filter(|_| res.status != RunStatus::Cancelled)
            .map(|e| e.code.as_str());
        let budget_stop = matches!(
            stop_code,
            Some(CODE_BUDGET_EXHAUSTED | CODE_STEP_LIMIT_REACHED)
        );
        if res.status == RunStatus::Completed
            && stop_code != Some(CODE_BUDGET_EXHAUSTED)
            && self
                .start_next_followup(task, "Running queued follow-up...")
                .await?
        {
            return Ok(false);
        }
        let status = if budget_stop {
            TaskStatus::Stopped
        } else {
            TaskStatus::from_run_status(res.status)
        };
        let preview = res
            .output
            .as_deref()
            .or(res.partial_output.as_deref())
            .map(|s| clip_preview(s, self.env.runtime.task_output_preview_chars));
        let finished = self
            .store()
            .finish_task(
                &task.id,
                TerminalUpdate {
                    status,
                    output_preview: preview.as_deref(),
                    error_code: res.error.as_ref().map(|e| e.code.as_str()),
                    error_message: res.error.as_ref().map(|e| e.message.as_str()),
                },
                self.now_ms(),
            )
            .await?;
        if let Some(finished) = finished {
            self.emit(TaskEvent::Terminal { task: finished });
        }
        Ok(true)
    }

    /// Leaves `waiting` for `running` and announces it, unless the Task finished meanwhile.
    pub(super) async fn leave_waiting(
        &self,
        task: &Task,
        summary: &str,
    ) -> Result<(), OrchestratorError> {
        let cleared = self
            .store()
            .clear_task_waiting(&task.id, summary, self.now_ms())
            .await?;
        if cleared.is_some_and(|t| t.status == TaskStatus::Running) {
            self.emit_progress(task, TaskStatus::Running, None, None, Some(summary));
        }
        Ok(())
    }

    /// Submits the oldest pending followup, if any. `true` when a turn was started.
    async fn start_next_followup(
        &self,
        task: &Task,
        summary: &str,
    ) -> Result<bool, OrchestratorError> {
        let Some(next) = self.store().next_pending_followup(&task.id).await? else {
            return Ok(false);
        };
        let (session, prompt) = self.followup_target(task, &next.text).await?;
        let session = session.as_str();
        let Ok(turn) = self
            .submit(&Self::caller_of(task), session, &prompt, next.source)
            .await
        else {
            return Ok(false);
        };
        self.store()
            .mark_followup_submitted(&next.id, &turn.turn_id, self.now_ms())
            .await?;
        self.store()
            .mark_task_turn_running(&task.id, session, &turn.turn_id, summary, self.now_ms())
            .await?;
        Ok(true)
    }
}

fn clip_preview(text: &str, max_chars: usize) -> String {
    let cleaned = crate::strip_thinking_blocks(text);
    let trimmed = cleaned.trim();
    if trimmed.chars().count() <= max_chars {
        return trimmed.to_owned();
    }
    let mut out: String = trimmed.chars().take(max_chars).collect();
    out.push('…');
    out
}
