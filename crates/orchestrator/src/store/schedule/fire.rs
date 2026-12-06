//! Recording that a schedule fired. The update is guarded by the `next_due_at` the scheduler
//! read, so a schedule is never fired twice for the same due time, and it runs inside the
//! transaction that creates the spawned Task.
use super::codec::map_schedule;
use crate::error::OrchestratorError;
use crate::schedule::{ScheduleStatus, ScheduleView};
use crate::store::SessionStore;
use crate::store::codec::db;
use sqlx::{Sqlite, Transaction};

#[derive(Debug, Clone)]
pub(crate) struct ScheduleFire {
    pub schedule_id: String,
    /// The `next_due_at` the scheduler read; the fire is a no-op when it no longer matches.
    pub expected_due_at: i64,
    pub fired_at: i64,
    pub next_status: ScheduleStatus,
    pub next_due_at: Option<i64>,
}

const FIRE_SQL: &str = "UPDATE schedules SET status = ?3, next_due_at = ?4, last_run_at = ?5, \
     updated_at = ?5, last_task_id = COALESCE(?6, last_task_id), \
     reused_session_id = CASE WHEN session_mode = 'reuse_session' \
         THEN COALESCE(reused_session_id, ?7) ELSE reused_session_id END \
     WHERE id = ?1 AND next_due_at = ?2 AND status IN ('pending', 'active')";

impl ScheduleFire {
    /// `false` when another fire or a pause/delete got there first.
    pub(crate) async fn apply_in_tx(
        &self,
        tx: &mut Transaction<'_, Sqlite>,
        task: Option<(&str, &str)>,
    ) -> Result<bool, OrchestratorError> {
        let (task_id, session_id) = task.unzip();
        let done = sqlx::query(FIRE_SQL)
            .bind(&self.schedule_id)
            .bind(self.expected_due_at)
            .bind(self.next_status.as_str())
            .bind(self.next_due_at)
            .bind(self.fired_at)
            .bind(task_id)
            .bind(session_id)
            .execute(&mut **tx)
            .await
            .map_err(db("record schedule fire"))?;
        Ok(done.rows_affected() == 1)
    }
}

impl SessionStore {
    /// Fires a schedule without a Task (a reminder, or a spawn that failed). `None` when the
    /// schedule was already fired.
    pub(crate) async fn fire_schedule_without_task(
        &self,
        fire: &ScheduleFire,
    ) -> Result<Option<ScheduleView>, OrchestratorError> {
        let mut tx = self.pool.begin().await.map_err(db("begin schedule fire"))?;
        if !fire.apply_in_tx(&mut tx, None).await? {
            let _ = tx.rollback().await;
            return Ok(None);
        }
        let row = sqlx::query("SELECT * FROM schedules WHERE id = ?1")
            .bind(&fire.schedule_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(db("read fired schedule"))?;
        tx.commit().await.map_err(db("commit schedule fire"))?;
        Ok(Some(map_schedule(&row)))
    }
}
