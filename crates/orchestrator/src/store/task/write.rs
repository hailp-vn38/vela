//! State transitions of a Task row. `now_ms` always comes from the `Clock` port.
use crate::error::{ErrorCode, OrchestratorError};
use crate::store::SessionStore;
use crate::store::codec::db;
use crate::task::{ScopeFilter, Task, TaskStatus};

#[derive(Clone, Copy)]
pub(crate) struct ProgressUpdate<'a> {
    pub active_subagent: Option<&'a str>,
    pub active_tool: Option<&'a str>,
    pub progress_summary: Option<&'a str>,
}

impl<'a> ProgressUpdate<'a> {
    /// Only the summary changes; no subagent or tool is active.
    pub(crate) fn summary(text: &'a str) -> Self {
        Self {
            active_subagent: None,
            active_tool: None,
            progress_summary: Some(text),
        }
    }
}

pub(crate) struct TerminalUpdate<'a> {
    pub status: TaskStatus,
    pub output_preview: Option<&'a str>,
    pub error_code: Option<&'a str>,
    pub error_message: Option<&'a str>,
}

/// A Task going back to an unfinished status can collide with a newer Task of the same key.
fn reactivate(op: &'static str) -> impl Fn(sqlx::Error) -> OrchestratorError {
    move |error| match error {
        sqlx::Error::Database(d) if d.is_unique_violation() => OrchestratorError::new(
            ErrorCode::InvalidInput,
            "another unfinished task already has the same dedupe key",
        ),
        other => db(op)(other),
    }
}

impl SessionStore {
    pub(crate) async fn update_task_progress(
        &self,
        task_id: &str,
        update: ProgressUpdate<'_>,
        now_ms: i64,
    ) -> Result<(), OrchestratorError> {
        sqlx::query(
            "UPDATE tasks SET active_subagent = COALESCE(?2, active_subagent), \
             active_tool = ?3, progress_summary = COALESCE(?4, progress_summary), updated_at = ?5 \
             WHERE id = ?1 AND status IN ('queued', 'running')",
        )
        .bind(task_id)
        .bind(update.active_subagent)
        .bind(update.active_tool)
        .bind(update.progress_summary)
        .bind(now_ms)
        .execute(&self.pool)
        .await
        .map_err(db("update task progress"))?;
        Ok(())
    }

    /// Records the separate session a recipe Task takes its followups in.
    pub(crate) async fn set_followup_session(
        &self,
        task_id: &str,
        session_id: &str,
    ) -> Result<(), OrchestratorError> {
        sqlx::query("UPDATE tasks SET followup_session_id = ?2 WHERE id = ?1")
            .bind(task_id)
            .bind(session_id)
            .execute(&self.pool)
            .await
            .map_err(db("set followup session"))?;
        Ok(())
    }

    pub(crate) async fn mark_task_turn_running(
        &self,
        task_id: &str,
        session_id: &str,
        turn_id: &str,
        summary: &str,
        now_ms: i64,
    ) -> Result<Option<Task>, OrchestratorError> {
        sqlx::query(
            "UPDATE tasks SET active_session_id = ?2, latest_turn_id = ?3, status = 'running', \
             active_subagent = NULL, active_tool = NULL, progress_summary = ?4, \
             wait_reason = NULL, next_attempt_at = NULL, error_code = NULL, error_message = NULL, \
             started_at = COALESCE(started_at, ?5), finished_at = NULL, updated_at = ?5 \
             WHERE id = ?1",
        )
        .bind(task_id)
        .bind(session_id)
        .bind(turn_id)
        .bind(summary)
        .bind(now_ms)
        .execute(&self.pool)
        .await
        .map_err(reactivate("mark task turn running"))?;
        self.get_task_unscoped(task_id).await
    }

    /// Only an unfinished Task can start waiting: a late event never revives a finished one.
    pub(crate) async fn mark_task_waiting(
        &self,
        task_id: &str,
        wait_reason: Option<&str>,
        next_attempt_at: Option<i64>,
        summary: &str,
        error: (Option<&str>, Option<&str>),
        now_ms: i64,
    ) -> Result<Option<Task>, OrchestratorError> {
        sqlx::query(
            "UPDATE tasks SET status = 'waiting', active_subagent = NULL, active_tool = NULL, \
             progress_summary = ?2, wait_reason = ?3, next_attempt_at = ?4, error_code = ?5, \
             error_message = ?6, finished_at = NULL, updated_at = ?7 \
             WHERE id = ?1 AND status IN ('queued', 'running', 'waiting')",
        )
        .bind(task_id)
        .bind(summary)
        .bind(wait_reason)
        .bind(next_attempt_at)
        .bind(error.0)
        .bind(error.1)
        .bind(now_ms)
        .execute(&self.pool)
        .await
        .map_err(db("mark task waiting"))?;
        self.get_task_unscoped(task_id).await
    }

    pub(crate) async fn clear_task_waiting(
        &self,
        task_id: &str,
        summary: &str,
        now_ms: i64,
    ) -> Result<Option<Task>, OrchestratorError> {
        sqlx::query(
            "UPDATE tasks SET status = 'running', progress_summary = ?2, wait_reason = NULL, \
             next_attempt_at = NULL, error_code = NULL, error_message = NULL, finished_at = NULL, \
             updated_at = ?3 WHERE id = ?1 AND status = 'waiting'",
        )
        .bind(task_id)
        .bind(summary)
        .bind(now_ms)
        .execute(&self.pool)
        .await
        .map_err(db("clear task waiting"))?;
        self.get_task_unscoped(task_id).await
    }

    /// Reopens a Task that stopped `interrupted` because its run resumed after an operator
    /// resolved the unknown tool outcome.
    pub(crate) async fn reopen_task(
        &self,
        task_id: &str,
        summary: &str,
        now_ms: i64,
    ) -> Result<Option<Task>, OrchestratorError> {
        sqlx::query(
            "UPDATE tasks SET status = 'running', progress_summary = ?2, error_code = NULL, \
             error_message = NULL, finished_at = NULL, updated_at = ?3 \
             WHERE id = ?1 AND status IN ('interrupted', 'waiting')",
        )
        .bind(task_id)
        .bind(summary)
        .bind(now_ms)
        .execute(&self.pool)
        .await
        .map_err(reactivate("reopen task"))?;
        self.get_task_unscoped(task_id).await
    }

    pub(crate) async fn finish_task(
        &self,
        task_id: &str,
        term: TerminalUpdate<'_>,
        now_ms: i64,
    ) -> Result<Option<Task>, OrchestratorError> {
        let summary = match term.status {
            TaskStatus::Completed => "Completed",
            TaskStatus::Cancelled => "Cancelled",
            TaskStatus::Interrupted => "Interrupted",
            TaskStatus::Stopped => "Stopped",
            _ => "Failed",
        };
        sqlx::query(
            "UPDATE tasks SET status = ?2, active_subagent = NULL, active_tool = NULL, \
             progress_summary = ?3, output_preview = COALESCE(?4, output_preview), \
             wait_reason = NULL, next_attempt_at = NULL, error_code = ?5, error_message = ?6, \
             updated_at = ?7, finished_at = ?7 WHERE id = ?1",
        )
        .bind(task_id)
        .bind(term.status.as_str())
        .bind(summary)
        .bind(term.output_preview)
        .bind(term.error_code)
        .bind(term.error_message)
        .bind(now_ms)
        .execute(&self.pool)
        .await
        .map_err(db("finish task"))?;
        self.get_task_unscoped(task_id).await
    }

    /// Deletes the row and, by cascade, its followups.
    pub(crate) async fn delete_task(
        &self,
        scope: &ScopeFilter,
        task_id: &str,
    ) -> Result<(), OrchestratorError> {
        let task = self.get_task(scope, task_id).await?;
        sqlx::query("DELETE FROM tasks WHERE id = ?1")
            .bind(&task.id)
            .execute(&self.pool)
            .await
            .map_err(db("delete task"))?;
        Ok(())
    }
}
