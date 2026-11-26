use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqlitePool};
use thiserror::Error;

use crate::database::Database;

use super::flow::{CrawlFlow, CrawlFlowError, builtin_flows};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FlowOrigin {
    Builtin,
    User,
}

#[derive(Clone, Debug, Serialize)]
pub struct StoredCrawlFlow {
    pub flow: CrawlFlow,
    pub origin: FlowOrigin,
    pub enabled: bool,
    pub enabled_at: Option<i64>,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum CrawlFlowRepositoryError {
    #[error("crawl flow not found")]
    NotFound,
    #[error("built-in crawl flows cannot be deleted")]
    BuiltinImmutable,
    #[error("a user crawl flow cannot use a built-in id")]
    BuiltinIdCollision,
    #[error("crawl flow definition is invalid")]
    InvalidFlow,
    #[error("crawl flow storage failed")]
    Storage,
}

#[derive(FromRow)]
struct FlowRow {
    id: String,
    definition_json: Option<String>,
    origin: String,
    enabled: i64,
    enabled_at: Option<i64>,
}

#[derive(Clone)]
pub struct CrawlFlowRepository {
    pool: SqlitePool,
}

impl CrawlFlowRepository {
    pub fn new(database: &Database) -> Self {
        Self {
            pool: database.pool().clone(),
        }
    }

    pub async fn list(&self) -> Result<Vec<StoredCrawlFlow>, CrawlFlowRepositoryError> {
        let mut flows = BTreeMap::new();
        for builtin in builtin_flows().map_err(map_flow_error)? {
            flows.insert(
                builtin.flow.id.clone(),
                StoredCrawlFlow {
                    flow: builtin.flow,
                    origin: FlowOrigin::Builtin,
                    enabled: builtin.enabled,
                    enabled_at: None,
                },
            );
        }

        let rows = sqlx::query_as::<_, FlowRow>(
            "SELECT id, definition_json, origin, enabled, enabled_at FROM crawl_flows ORDER BY id",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|_| CrawlFlowRepositoryError::Storage)?;

        for row in rows {
            match row.origin.as_str() {
                "builtin" => {
                    let flow = flows
                        .get_mut(&row.id)
                        .ok_or(CrawlFlowRepositoryError::Storage)?;
                    if row.definition_json.is_some() {
                        return Err(CrawlFlowRepositoryError::Storage);
                    }
                    flow.enabled = row.enabled != 0;
                    flow.enabled_at = row.enabled_at;
                }
                "user" => {
                    let document = row
                        .definition_json
                        .as_deref()
                        .ok_or(CrawlFlowRepositoryError::Storage)?;
                    let flow = CrawlFlow::from_json(document).map_err(map_flow_error)?;
                    if flow.id != row.id || flows.contains_key(&row.id) {
                        return Err(CrawlFlowRepositoryError::BuiltinIdCollision);
                    }
                    flows.insert(
                        row.id,
                        StoredCrawlFlow {
                            flow,
                            origin: FlowOrigin::User,
                            enabled: row.enabled != 0,
                            enabled_at: row.enabled_at,
                        },
                    );
                }
                _ => return Err(CrawlFlowRepositoryError::Storage),
            }
        }
        Ok(flows.into_values().collect())
    }

    pub async fn get(&self, id: &str) -> Result<Option<StoredCrawlFlow>, CrawlFlowRepositoryError> {
        Ok(self
            .list()
            .await?
            .into_iter()
            .find(|flow| flow.flow.id == id))
    }

    pub async fn upsert_user(&self, flow: &CrawlFlow) -> Result<(), CrawlFlowRepositoryError> {
        flow.validate()
            .map_err(|_| CrawlFlowRepositoryError::InvalidFlow)?;
        if builtin_flows()
            .map_err(map_flow_error)?
            .iter()
            .any(|builtin| builtin.flow.id == flow.id)
        {
            return Err(CrawlFlowRepositoryError::BuiltinIdCollision);
        }
        let definition =
            serde_json::to_string(flow).map_err(|_| CrawlFlowRepositoryError::Storage)?;
        let result = sqlx::query(
            "INSERT INTO crawl_flows (id, definition_json, origin, enabled, revision, created_at, updated_at) \
             VALUES (?, ?, 'user', 0, 1, unixepoch(), unixepoch()) \
             ON CONFLICT(id) DO UPDATE SET definition_json = excluded.definition_json, \
                 revision = crawl_flows.revision + 1, updated_at = unixepoch() \
             WHERE crawl_flows.origin = 'user'",
        )
        .bind(&flow.id)
        .bind(definition)
        .execute(&self.pool)
        .await
        .map_err(|_| CrawlFlowRepositoryError::Storage)?;
        if result.rows_affected() == 0 {
            return Err(CrawlFlowRepositoryError::BuiltinIdCollision);
        }
        Ok(())
    }

    pub async fn set_enabled(
        &self,
        id: &str,
        enabled: bool,
    ) -> Result<(), CrawlFlowRepositoryError> {
        let is_builtin = builtin_flows()
            .map_err(map_flow_error)?
            .iter()
            .any(|builtin| builtin.flow.id == id);
        if is_builtin {
            let result = sqlx::query(
                "INSERT INTO crawl_flows (id, definition_json, origin, enabled, enabled_at, revision, created_at, updated_at) \
                 VALUES (?, NULL, 'builtin', ?, CASE WHEN ? = 1 THEN unixepoch() ELSE NULL END, 1, unixepoch(), unixepoch()) \
                 ON CONFLICT(id) DO UPDATE SET enabled = excluded.enabled, \
                     enabled_at = CASE WHEN excluded.enabled = 1 THEN COALESCE(crawl_flows.enabled_at, excluded.enabled_at) ELSE NULL END, \
                     revision = crawl_flows.revision + 1, updated_at = unixepoch() \
                 WHERE crawl_flows.origin = 'builtin'",
            )
            .bind(id)
            .bind(i64::from(enabled))
            .bind(i64::from(enabled))
            .execute(&self.pool)
            .await
            .map_err(|_| CrawlFlowRepositoryError::Storage)?;
            if result.rows_affected() == 0 {
                return Err(CrawlFlowRepositoryError::BuiltinIdCollision);
            }
            return Ok(());
        }

        let result = sqlx::query(
            "UPDATE crawl_flows SET enabled = ?, \
                 enabled_at = CASE WHEN ? = 1 THEN COALESCE(enabled_at, unixepoch()) ELSE NULL END, \
                 revision = revision + 1, updated_at = unixepoch() \
             WHERE id = ? AND origin = 'user'",
        )
        .bind(i64::from(enabled))
        .bind(i64::from(enabled))
        .bind(id)
        .execute(&self.pool)
        .await
        .map_err(|_| CrawlFlowRepositoryError::Storage)?;
        if result.rows_affected() == 0 {
            return Err(CrawlFlowRepositoryError::NotFound);
        }
        Ok(())
    }

    pub async fn delete_user(&self, id: &str) -> Result<(), CrawlFlowRepositoryError> {
        if builtin_flows()
            .map_err(map_flow_error)?
            .iter()
            .any(|builtin| builtin.flow.id == id)
        {
            return Err(CrawlFlowRepositoryError::BuiltinImmutable);
        }
        let result = sqlx::query("DELETE FROM crawl_flows WHERE id = ? AND origin = 'user'")
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(|_| CrawlFlowRepositoryError::Storage)?;
        if result.rows_affected() == 0 {
            return Err(CrawlFlowRepositoryError::NotFound);
        }
        Ok(())
    }
}

fn map_flow_error(_error: CrawlFlowError) -> CrawlFlowRepositoryError {
    CrawlFlowRepositoryError::Storage
}

#[cfg(test)]
mod tests;
