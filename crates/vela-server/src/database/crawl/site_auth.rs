use sqlx::{FromRow, SqlitePool};

use crate::database::Database;

use crate::services::crawl::site_auth::AuthError;

#[derive(Clone)]
pub(crate) struct SiteSessionStore {
    pool: SqlitePool,
}

#[derive(FromRow)]
pub(crate) struct SessionRecord {
    pub(crate) sealed_jar: String,
    pub(crate) captured_at: i64,
    pub(crate) state: String,
}

impl SiteSessionStore {
    pub(crate) fn new(database: &Database) -> Self {
        Self {
            pool: database.pool().clone(),
        }
    }

    pub(crate) async fn get(&self, flow_id: &str) -> Result<Option<SessionRecord>, AuthError> {
        sqlx::query_as::<_, SessionRecord>(
            "SELECT sealed_jar, captured_at, state FROM crawl_sessions WHERE flow_id = ?",
        )
        .bind(flow_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(|_| AuthError::Storage)
    }

    pub(crate) async fn put(
        &self,
        flow_id: &str,
        sealed_jar: &str,
        captured_at: i64,
    ) -> Result<(), AuthError> {
        sqlx::query(
            "INSERT INTO crawl_sessions (flow_id, sealed_jar, captured_at, expires_at, state) \
             VALUES (?, ?, ?, NULL, 'ready') \
             ON CONFLICT(flow_id) DO UPDATE SET sealed_jar = excluded.sealed_jar, \
               captured_at = MAX(excluded.captured_at, crawl_sessions.captured_at + 1), \
               expires_at = NULL, state = 'ready'",
        )
        .bind(flow_id)
        .bind(sealed_jar)
        .bind(captured_at)
        .execute(&self.pool)
        .await
        .map_err(|_| AuthError::Storage)?;
        Ok(())
    }

    pub(crate) async fn invalidate(
        &self,
        flow_id: &str,
        generation: i64,
    ) -> Result<Option<i64>, AuthError> {
        sqlx::query(
            "UPDATE crawl_sessions SET state = 'invalid' \
             WHERE flow_id = ? AND captured_at = ? AND state = 'ready'",
        )
        .bind(flow_id)
        .bind(generation)
        .execute(&self.pool)
        .await
        .map_err(|_| AuthError::Storage)?;
        let current_generation: Option<i64> = sqlx::query_scalar(
            "SELECT captured_at FROM crawl_sessions WHERE flow_id = ? AND captured_at = ?",
        )
        .bind(flow_id)
        .bind(generation)
        .fetch_optional(&self.pool)
        .await
        .map_err(|_| AuthError::Storage)?;
        Ok(current_generation)
    }
}
