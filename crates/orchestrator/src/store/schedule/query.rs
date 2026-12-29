//! Reads of `schedules`.
use super::codec::map_schedule;
use crate::error::{ErrorCode, OrchestratorError};
use crate::schedule::{ScheduleFilter, ScheduleView};
use crate::store::SessionStore;
use crate::store::codec::db;
use crate::task::ScopeFilter;
use sqlx::{QueryBuilder, Sqlite};

const OPEN: &str = "('pending', 'active')";

impl SessionStore {
    pub(crate) async fn get_schedule_unscoped(
        &self,
        id: &str,
    ) -> Result<Option<ScheduleView>, OrchestratorError> {
        let row = sqlx::query("SELECT * FROM schedules WHERE id = ?1")
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .map_err(db("get schedule"))?;
        Ok(row.as_ref().map(map_schedule))
    }

    /// `NotFound` both when the schedule does not exist and when it is outside `scope`.
    pub(crate) async fn get_schedule(
        &self,
        scope: &ScopeFilter,
        id: &str,
    ) -> Result<ScheduleView, OrchestratorError> {
        self.get_schedule_unscoped(id)
            .await?
            .filter(|s| scope.allows(&s.owner_id, &s.workspace_id))
            .ok_or_else(|| {
                OrchestratorError::new(ErrorCode::NotFound, format!("schedule '{id}' not found"))
            })
    }

    /// Soonest first.
    pub(crate) async fn list_schedules(
        &self,
        filter: &ScheduleFilter,
        max_page_size: u32,
    ) -> Result<Vec<ScheduleView>, OrchestratorError> {
        let limit = filter
            .limit
            .unwrap_or(max_page_size)
            .clamp(1, max_page_size);
        let mut qb: QueryBuilder<Sqlite> = QueryBuilder::new("SELECT * FROM schedules WHERE 1=1");
        if let ScopeFilter::Of(scope) = &filter.scope {
            qb.push(" AND owner_id = ").push_bind(&scope.owner_id);
            qb.push(" AND workspace_id = ")
                .push_bind(&scope.workspace_id);
        }
        if let Some(status) = filter.status {
            qb.push(" AND status = ").push_bind(status.as_str());
        }
        if filter.active_only {
            qb.push(format!(" AND status IN {OPEN}"));
        }
        if let Some(kind) = filter.action_kind {
            qb.push(" AND action_kind = ").push_bind(kind.as_str());
        }
        if let Some(from) = filter.from_ms {
            qb.push(" AND COALESCE(next_due_at, due_at, created_at) >= ")
                .push_bind(from);
        }
        if let Some(to) = filter.to_ms {
            qb.push(" AND COALESCE(next_due_at, due_at, created_at) <= ")
                .push_bind(to);
        }
        qb.push(" ORDER BY COALESCE(next_due_at, due_at, created_at) ASC, rowid ASC LIMIT ");
        qb.push_bind(i64::from(limit));
        let rows = qb
            .build()
            .fetch_all(&self.pool)
            .await
            .map_err(db("list schedules"))?;
        Ok(rows.iter().map(map_schedule).collect())
    }

    /// Open schedules whose `next_due_at` is at or before `now_ms`, oldest first.
    pub(crate) async fn due_schedules(
        &self,
        now_ms: i64,
    ) -> Result<Vec<ScheduleView>, OrchestratorError> {
        let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT * FROM schedules WHERE status IN {OPEN} AND next_due_at IS NOT NULL \
             AND next_due_at <= ?1 ORDER BY next_due_at ASC LIMIT 32"
        )))
        .bind(now_ms)
        .fetch_all(&self.pool)
        .await
        .map_err(db("list due schedules"))?;
        Ok(rows.iter().map(map_schedule).collect())
    }
}
