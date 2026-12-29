//! Reads of `tasks`.
use super::codec::map_task;
use crate::error::{ErrorCode, OrchestratorError};
use crate::store::SessionStore;
use crate::store::codec::db;
use crate::task::{ScopeFilter, Task, TaskFilter, TaskSource};
use crate::types::Page;
use sqlx::{QueryBuilder, Sqlite};

const ACTIVE: &str = "('queued', 'running', 'waiting')";

impl SessionStore {
    pub(crate) async fn get_task_unscoped(
        &self,
        task_id: &str,
    ) -> Result<Option<Task>, OrchestratorError> {
        let row = sqlx::query("SELECT * FROM tasks WHERE id = ?1")
            .bind(task_id)
            .fetch_optional(&self.pool)
            .await
            .map_err(db("get task"))?;
        Ok(row.as_ref().map(map_task))
    }

    /// `NotFound` both when the Task does not exist and when it is outside `scope`.
    pub(crate) async fn get_task(
        &self,
        scope: &ScopeFilter,
        task_id: &str,
    ) -> Result<Task, OrchestratorError> {
        self.get_task_unscoped(task_id)
            .await?
            .filter(|t| scope.allows(&t.owner_id, &t.workspace_id))
            .ok_or_else(|| {
                OrchestratorError::new(ErrorCode::NotFound, format!("task '{task_id}' not found"))
            })
    }

    pub(crate) async fn find_active_task_by_key(
        &self,
        key: &str,
    ) -> Result<Option<Task>, OrchestratorError> {
        let row = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT * FROM tasks WHERE dedupe_key = ?1 AND status IN {ACTIVE}"
        )))
        .bind(key)
        .fetch_optional(&self.pool)
        .await
        .map_err(db("find task by key"))?;
        Ok(row.as_ref().map(map_task))
    }

    /// Up to `limit` Tasks that finished before `before_ms`, oldest first. The newest `keep_per_key`
    /// Tasks of each `dedupe_key` are left out.
    pub(crate) async fn expired_task_ids(
        &self,
        before_ms: i64,
        keep_per_key: u32,
        limit: u32,
    ) -> Result<Vec<String>, OrchestratorError> {
        sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT id FROM (SELECT id, status, dedupe_key, finished_at, ROW_NUMBER() OVER \
             (PARTITION BY dedupe_key ORDER BY created_at DESC, id DESC) AS newest FROM tasks) \
             WHERE status NOT IN {ACTIVE} AND finished_at < ?1 \
             AND (dedupe_key IS NULL OR newest > ?2) ORDER BY finished_at LIMIT ?3"
        )))
        .bind(before_ms)
        .bind(keep_per_key)
        .bind(limit)
        .fetch_all(&self.pool)
        .await
        .map_err(db("list expired tasks"))
    }

    /// Every unfinished Task of every scope, oldest first (startup recovery).
    pub(crate) async fn list_active_tasks(&self) -> Result<Vec<Task>, OrchestratorError> {
        let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT * FROM tasks WHERE status IN {ACTIVE} ORDER BY created_at ASC"
        )))
        .fetch_all(&self.pool)
        .await
        .map_err(db("list active tasks"))?;
        Ok(rows.iter().map(map_task).collect())
    }

    /// Source of the newest Task whose root session is `root_session_id`, if any.
    pub(crate) async fn task_source_of_session(
        &self,
        root_session_id: &str,
    ) -> Result<Option<TaskSource>, OrchestratorError> {
        let source: Option<String> = sqlx::query_scalar(
            "SELECT source FROM tasks WHERE session_id = ?1 OR active_session_id = ?1 \
             ORDER BY created_at DESC, rowid DESC LIMIT 1",
        )
        .bind(root_session_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(db("task source of session"))?;
        Ok(source.as_deref().map(TaskSource::from_db))
    }

    pub(crate) async fn count_tasks_for_session(
        &self,
        session_id: &str,
    ) -> Result<i64, OrchestratorError> {
        sqlx::query_scalar("SELECT COUNT(*) FROM tasks WHERE session_id = ?1")
            .bind(session_id)
            .fetch_one(&self.pool)
            .await
            .map_err(db("count tasks of session"))
    }

    /// Newest first. The cursor is the number of Tasks already returned.
    pub(crate) async fn list_tasks(
        &self,
        filter: &TaskFilter,
        max_page_size: u32,
    ) -> Result<Page<Task>, OrchestratorError> {
        let limit = filter
            .limit
            .unwrap_or(max_page_size)
            .clamp(1, max_page_size);
        let offset = match filter.cursor.as_deref() {
            None => i64::try_from(filter.offset.unwrap_or(0)).unwrap_or(i64::MAX),
            Some(raw) => raw.parse::<i64>().ok().filter(|n| *n >= 0).ok_or_else(|| {
                OrchestratorError::new(ErrorCode::InvalidInput, "invalid task cursor")
            })?,
        };
        let mut qb: QueryBuilder<Sqlite> = QueryBuilder::new("SELECT * FROM tasks WHERE 1=1");
        apply_filter(&mut qb, filter);
        qb.push(" ORDER BY created_at DESC, rowid DESC LIMIT ");
        qb.push_bind(i64::from(limit) + 1);
        qb.push(" OFFSET ");
        qb.push_bind(offset);
        let rows = qb
            .build()
            .fetch_all(&self.pool)
            .await
            .map_err(db("list tasks"))?;
        let mut items: Vec<Task> = rows.iter().map(map_task).collect();
        let more = items.len() > limit as usize;
        items.truncate(limit as usize);
        let next_cursor = more.then(|| (offset + i64::from(limit)).to_string());
        Ok(Page { items, next_cursor })
    }
}

impl SessionStore {
    /// Number of Tasks matching `filter`; `limit`, `cursor` and `offset` are ignored.
    pub(crate) async fn count_tasks(&self, filter: &TaskFilter) -> Result<u64, OrchestratorError> {
        let mut qb: QueryBuilder<Sqlite> =
            QueryBuilder::new("SELECT COUNT(*) FROM tasks WHERE 1=1");
        apply_filter(&mut qb, filter);
        let count: i64 = qb
            .build_query_scalar()
            .fetch_one(&self.pool)
            .await
            .map_err(db("count tasks"))?;
        Ok(u64::try_from(count).unwrap_or(0))
    }
}

fn apply_filter(qb: &mut QueryBuilder<Sqlite>, filter: &TaskFilter) {
    if let ScopeFilter::Of(scope) = &filter.scope {
        qb.push(" AND owner_id = ").push_bind(&scope.owner_id);
        qb.push(" AND workspace_id = ")
            .push_bind(&scope.workspace_id);
    }
    if let Some(status) = filter.status {
        qb.push(" AND status = ").push_bind(status.as_str());
    }
    if filter.active_only {
        qb.push(format!(" AND status IN {ACTIVE}"));
    }
    if let Some(source) = filter.source {
        qb.push(" AND source = ").push_bind(source.as_str());
    }
    if let Some(agent_id) = &filter.agent_id {
        qb.push(" AND agent_id = ").push_bind(agent_id.as_str());
    }
    if let Some(key) = &filter.dedupe_key {
        qb.push(" AND dedupe_key = ").push_bind(key.as_str());
    }
    if let Some(query) = filter
        .query
        .as_deref()
        .map(str::trim)
        .filter(|q| !q.is_empty())
    {
        let pattern = format!("%{}%", query.to_lowercase());
        qb.push(" AND (LOWER(id) LIKE ").push_bind(pattern.clone());
        qb.push(" OR LOWER(title) LIKE ").push_bind(pattern.clone());
        qb.push(" OR LOWER(instructions) LIKE ")
            .push_bind(pattern.clone());
        qb.push(" OR LOWER(agent_id) LIKE ").push_bind(pattern);
        qb.push(")");
    }
}
