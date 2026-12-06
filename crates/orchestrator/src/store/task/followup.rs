//! `task_followups`: text queued for a Task until its session can take another turn.
use super::codec::map_followup;
use crate::error::OrchestratorError;
use crate::store::SessionStore;
use crate::store::codec::{db, new_id};
use crate::task::{Followup, FollowupStatus, TaskSource};

impl SessionStore {
    pub(super) async fn insert_followup_in_tx(
        tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
        id: &str,
        task_id: &str,
        text: &str,
        source: TaskSource,
        now_ms: i64,
    ) -> Result<(), OrchestratorError> {
        sqlx::query(
            "INSERT INTO task_followups(id, task_id, text, source, status, created_at) \
             VALUES(?1, ?2, ?3, ?4, 'pending', ?5)",
        )
        .bind(id)
        .bind(task_id)
        .bind(text)
        .bind(source.as_str())
        .bind(now_ms)
        .execute(&mut **tx)
        .await
        .map_err(db("enqueue followup"))?;
        Ok(())
    }

    pub(crate) async fn enqueue_followup(
        &self,
        task_id: &str,
        text: &str,
        source: TaskSource,
        now_ms: i64,
    ) -> Result<Followup, OrchestratorError> {
        let id = new_id();
        let mut tx = self.pool.begin().await.map_err(db("begin followup"))?;
        Self::insert_followup_in_tx(&mut tx, &id, task_id, text, source, now_ms).await?;
        tx.commit().await.map_err(db("commit followup"))?;
        Ok(Followup {
            id,
            task_id: task_id.to_owned(),
            text: text.to_owned(),
            source,
            status: FollowupStatus::Pending,
            submitted_turn_id: None,
            created_at: now_ms,
            submitted_at: None,
        })
    }

    pub(crate) async fn next_pending_followup(
        &self,
        task_id: &str,
    ) -> Result<Option<Followup>, OrchestratorError> {
        let row = sqlx::query(
            "SELECT * FROM task_followups WHERE task_id = ?1 AND status = 'pending' \
             ORDER BY created_at ASC, rowid ASC LIMIT 1",
        )
        .bind(task_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(db("next pending followup"))?;
        Ok(row.as_ref().map(map_followup))
    }

    pub(crate) async fn mark_followup_submitted(
        &self,
        followup_id: &str,
        turn_id: &str,
        now_ms: i64,
    ) -> Result<(), OrchestratorError> {
        sqlx::query(
            "UPDATE task_followups SET status = 'submitted', submitted_turn_id = ?2, \
             submitted_at = ?3 WHERE id = ?1",
        )
        .bind(followup_id)
        .bind(turn_id)
        .bind(now_ms)
        .execute(&self.pool)
        .await
        .map_err(db("mark followup submitted"))?;
        Ok(())
    }

    pub(crate) async fn cancel_pending_followups(
        &self,
        task_id: &str,
    ) -> Result<u64, OrchestratorError> {
        let done = sqlx::query(
            "UPDATE task_followups SET status = 'cancelled' \
             WHERE task_id = ?1 AND status = 'pending'",
        )
        .bind(task_id)
        .execute(&self.pool)
        .await
        .map_err(db("cancel pending followups"))?;
        Ok(done.rows_affected())
    }

    pub(crate) async fn list_followups(
        &self,
        task_id: &str,
    ) -> Result<Vec<Followup>, OrchestratorError> {
        let rows = sqlx::query(
            "SELECT * FROM task_followups WHERE task_id = ?1 ORDER BY created_at ASC, rowid ASC",
        )
        .bind(task_id)
        .fetch_all(&self.pool)
        .await
        .map_err(db("list followups"))?;
        Ok(rows.iter().map(map_followup).collect())
    }
}
