//! Inserts, status changes and deletes of `schedules`.
use super::codec::encode_references;
use crate::error::{ErrorCode, OrchestratorError};
use crate::schedule::{ScheduleStatus, ScheduleView};
use crate::store::SessionStore;
use crate::store::codec::db;
use crate::task::ScopeFilter;

impl SessionStore {
    pub(crate) async fn insert_schedule(&self, s: &ScheduleView) -> Result<(), OrchestratorError> {
        sqlx::query(
            "INSERT INTO schedules(id, owner_id, workspace_id, title, notes, action_kind, \
             agent_id, session_mode, priority, references_json, schedule_kind, due_at, \
             cron_expr, timezone, status, next_due_at, created_at, updated_at) \
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)",
        )
        .bind(&s.id)
        .bind(&s.owner_id)
        .bind(&s.workspace_id)
        .bind(&s.title)
        .bind(&s.notes)
        .bind(s.action_kind.as_str())
        .bind(&s.agent_id)
        .bind(s.session_mode.as_str())
        .bind(s.priority.as_str())
        .bind(encode_references(&s.references))
        .bind(s.schedule_kind.as_str())
        .bind(s.due_at)
        .bind(&s.cron_expr)
        .bind(&s.timezone)
        .bind(s.status.as_str())
        .bind(s.next_due_at)
        .bind(s.created_at)
        .bind(s.updated_at)
        .execute(&self.pool)
        .await
        .map_err(db("insert schedule"))?;
        Ok(())
    }

    /// Sets the status and the next due time (`None` clears it). `note`, when given, replaces
    /// the resolution note.
    pub(crate) async fn set_schedule_status(
        &self,
        scope: &ScopeFilter,
        id: &str,
        status: ScheduleStatus,
        next_due_at: Option<i64>,
        note: Option<&str>,
        now_ms: i64,
    ) -> Result<ScheduleView, OrchestratorError> {
        self.get_schedule(scope, id).await?;
        sqlx::query(
            "UPDATE schedules SET status = ?2, next_due_at = ?3, \
             resolution_note = COALESCE(?4, resolution_note), updated_at = ?5 WHERE id = ?1",
        )
        .bind(id)
        .bind(status.as_str())
        .bind(next_due_at)
        .bind(note)
        .bind(now_ms)
        .execute(&self.pool)
        .await
        .map_err(db("set schedule status"))?;
        self.get_schedule(scope, id).await
    }

    pub(crate) async fn delete_schedule(
        &self,
        scope: &ScopeFilter,
        id: &str,
    ) -> Result<(), OrchestratorError> {
        self.get_schedule(scope, id).await?;
        let done = sqlx::query("DELETE FROM schedules WHERE id = ?1")
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(db("delete schedule"))?;
        if done.rows_affected() == 0 {
            return Err(OrchestratorError::new(
                ErrorCode::NotFound,
                format!("schedule '{id}' not found"),
            ));
        }
        Ok(())
    }
}
