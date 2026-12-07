use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use sqlx::{FromRow, Row, SqlitePool};
use thiserror::Error;
use web_crawl::{KnownPage, KnownPages, Validators};

use crate::database::Database;

use crate::services::crawl::flow::{CrawlFlow, CrawlFlowError, builtin_flows};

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
    #[error("crawl flow already has an active run")]
    ActiveRun,
}

#[derive(Clone, Debug, Serialize)]
pub struct CrawlRunRecord {
    pub id: String,
    pub flow_id: String,
    pub trigger: String,
    pub status: String,
    pub queued_at: i64,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
    pub stop_reason: Option<String>,
    pub changed: usize,
    pub unchanged: usize,
    pub failed: usize,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct StoredKnownPages {
    pub known: KnownPages,
    pub wiki_paths: BTreeMap<String, String>,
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
                    // A built-in removed from the binary leaves only its state row behind.
                    let Some(flow) = flows.get_mut(&row.id) else {
                        continue;
                    };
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

    pub async fn credential(&self, id: &str) -> Result<Option<String>, CrawlFlowRepositoryError> {
        let value: Option<Option<String>> =
            sqlx::query_scalar("SELECT credential FROM crawl_flows WHERE id = ?")
                .bind(id)
                .fetch_optional(&self.pool)
                .await
                .map_err(|_| CrawlFlowRepositoryError::Storage)?;
        Ok(value.flatten())
    }

    pub async fn set_credential(
        &self,
        id: &str,
        credential: &str,
    ) -> Result<(), CrawlFlowRepositoryError> {
        let is_builtin = builtin_flows()
            .map_err(map_flow_error)?
            .iter()
            .any(|builtin| builtin.flow.id == id);
        let result = if is_builtin {
            sqlx::query(
                "INSERT INTO crawl_flows (id, definition_json, origin, credential, revision, created_at, updated_at) \
                 VALUES (?, NULL, 'builtin', ?, 1, unixepoch(), unixepoch()) \
                 ON CONFLICT(id) DO UPDATE SET credential = excluded.credential, \
                     revision = crawl_flows.revision + 1, updated_at = unixepoch() \
                 WHERE crawl_flows.origin = 'builtin'",
            )
            .bind(id)
            .bind(credential)
            .execute(&self.pool)
            .await
        } else {
            sqlx::query(
                "UPDATE crawl_flows SET credential = ?, revision = revision + 1, updated_at = unixepoch() \
                 WHERE id = ? AND origin = 'user'",
            )
            .bind(credential)
            .bind(id)
            .execute(&self.pool)
            .await
        }
        .map_err(|_| CrawlFlowRepositoryError::Storage)?;
        if result.rows_affected() == 0 {
            return Err(CrawlFlowRepositoryError::NotFound);
        }
        Ok(())
    }

    pub async fn enqueue_run(
        &self,
        id: &str,
        flow_id: &str,
        trigger: &str,
    ) -> Result<(), CrawlFlowRepositoryError> {
        let result = sqlx::query(
            "INSERT INTO crawl_runs (id, flow_id, \"trigger\", status, queued_at) \
             SELECT ?, ?, ?, 'queued', unixepoch() \
             WHERE NOT EXISTS (SELECT 1 FROM crawl_runs WHERE flow_id = ? AND status IN ('queued', 'running'))",
        )
        .bind(id)
        .bind(flow_id)
        .bind(trigger)
        .bind(flow_id)
        .execute(&self.pool)
        .await
        .map_err(|_| CrawlFlowRepositoryError::Storage)?;
        if result.rows_affected() == 0 {
            return Err(CrawlFlowRepositoryError::ActiveRun);
        }
        Ok(())
    }

    pub async fn run(&self, id: &str) -> Result<Option<CrawlRunRecord>, CrawlFlowRepositoryError> {
        let row = sqlx::query(
            "SELECT id, flow_id, \"trigger\", status, queued_at, started_at, finished_at, \
                    stop_reason, changed, unchanged, failed, error \
             FROM crawl_runs WHERE id = ?",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(|_| CrawlFlowRepositoryError::Storage)?;
        row.map(run_record_from_row).transpose()
    }

    pub async fn runs(
        &self,
        flow_id: &str,
        limit: u32,
    ) -> Result<Vec<CrawlRunRecord>, CrawlFlowRepositoryError> {
        let rows = sqlx::query(
            "SELECT id, flow_id, \"trigger\", status, queued_at, started_at, finished_at, \
                    stop_reason, changed, unchanged, failed, error \
             FROM crawl_runs WHERE flow_id = ? ORDER BY queued_at DESC, rowid DESC LIMIT ?",
        )
        .bind(flow_id)
        .bind(i64::from(limit.min(100)))
        .fetch_all(&self.pool)
        .await
        .map_err(|_| CrawlFlowRepositoryError::Storage)?;
        rows.into_iter().map(run_record_from_row).collect()
    }

    pub async fn latest_runs(
        &self,
    ) -> Result<BTreeMap<String, CrawlRunRecord>, CrawlFlowRepositoryError> {
        let rows = sqlx::query(
            "SELECT r.id, r.flow_id, r.\"trigger\", r.status, r.queued_at, r.started_at, \
                    r.finished_at, r.stop_reason, r.changed, r.unchanged, r.failed, r.error \
             FROM crawl_runs r WHERE r.rowid = (SELECT latest.rowid FROM crawl_runs latest \
               WHERE latest.flow_id = r.flow_id ORDER BY latest.queued_at DESC, latest.rowid DESC LIMIT 1)",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|_| CrawlFlowRepositoryError::Storage)?;
        rows.into_iter()
            .map(run_record_from_row)
            .map(|record| record.map(|record| (record.flow_id.clone(), record)))
            .collect()
    }

    pub async fn mark_started(&self, id: &str) -> Result<(), CrawlFlowRepositoryError> {
        sqlx::query("UPDATE crawl_runs SET status = 'running', started_at = unixepoch() WHERE id = ? AND status = 'queued'")
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(|_| CrawlFlowRepositoryError::Storage)?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn finish_run(
        &self,
        id: &str,
        status: &str,
        stop_reason: &str,
        changed: usize,
        unchanged: usize,
        failed: usize,
        error: Option<&str>,
    ) -> Result<(), CrawlFlowRepositoryError> {
        sqlx::query(
            "UPDATE crawl_runs SET status = ?, finished_at = unixepoch(), stop_reason = ?, \
                 changed = ?, unchanged = ?, failed = ?, error = ? WHERE id = ?",
        )
        .bind(status)
        .bind(stop_reason)
        .bind(changed as i64)
        .bind(unchanged as i64)
        .bind(failed as i64)
        .bind(error)
        .bind(id)
        .execute(&self.pool)
        .await
        .map_err(|_| CrawlFlowRepositoryError::Storage)?;
        Ok(())
    }

    pub async fn recover_interrupted(&self) -> Result<(), CrawlFlowRepositoryError> {
        sqlx::query(
            "UPDATE crawl_runs SET status = 'interrupted', finished_at = unixepoch(), \
                 stop_reason = 'server_restart', error = NULL WHERE status IN ('queued', 'running')",
        )
        .execute(&self.pool)
        .await
        .map_err(|_| CrawlFlowRepositoryError::Storage)?;
        Ok(())
    }

    pub async fn known_pages(
        &self,
        flow_id: &str,
    ) -> Result<StoredKnownPages, CrawlFlowRepositoryError> {
        let rows = sqlx::query(
            "SELECT url, etag, last_modified, content_hash, links_json, wiki_path \
             FROM crawl_pages WHERE flow_id = ?",
        )
        .bind(flow_id)
        .fetch_all(&self.pool)
        .await
        .map_err(|_| CrawlFlowRepositoryError::Storage)?;
        let mut stored = StoredKnownPages::default();
        for row in rows {
            let url: String = row
                .try_get("url")
                .map_err(|_| CrawlFlowRepositoryError::Storage)?;
            let content_hash: Vec<u8> = row
                .try_get("content_hash")
                .map_err(|_| CrawlFlowRepositoryError::Storage)?;
            let content_hash: [u8; 32] = content_hash
                .try_into()
                .map_err(|_| CrawlFlowRepositoryError::Storage)?;
            let links_json: String = row
                .try_get("links_json")
                .map_err(|_| CrawlFlowRepositoryError::Storage)?;
            let links =
                serde_json::from_str(&links_json).map_err(|_| CrawlFlowRepositoryError::Storage)?;
            let validators = Validators {
                etag: row
                    .try_get("etag")
                    .map_err(|_| CrawlFlowRepositoryError::Storage)?,
                last_modified: row
                    .try_get("last_modified")
                    .map_err(|_| CrawlFlowRepositoryError::Storage)?,
            };
            if let Some(path) = row
                .try_get::<Option<String>, _>("wiki_path")
                .map_err(|_| CrawlFlowRepositoryError::Storage)?
            {
                stored.wiki_paths.insert(url.clone(), path);
            }
            stored.known.pages.insert(
                url,
                KnownPage {
                    validators,
                    content_hash,
                    links,
                },
            );
        }
        Ok(stored)
    }

    pub async fn save_known_pages(
        &self,
        flow_id: &str,
        known: &KnownPages,
        wiki_paths: &BTreeMap<String, String>,
        seen: &[url::Url],
    ) -> Result<(), CrawlFlowRepositoryError> {
        let mut transaction = self
            .pool
            .begin()
            .await
            .map_err(|_| CrawlFlowRepositoryError::Storage)?;
        // Only pages answered in this run change, so only they are written and get `last_seen_at`.
        // A seen page missing from `known` was new and failed to publish; it stays unsaved.
        let seen_pages = seen
            .iter()
            .filter_map(|url| known.pages.get_key_value(url.as_str()));
        for (url, page) in seen_pages {
            let links = serde_json::to_string(&page.links)
                .map_err(|_| CrawlFlowRepositoryError::Storage)?;
            sqlx::query(
                "INSERT INTO crawl_pages (flow_id, url, etag, last_modified, content_hash, links_json, wiki_path, last_seen_at) \
                 VALUES (?, ?, ?, ?, ?, ?, ?, unixepoch()) \
                 ON CONFLICT(flow_id, url) DO UPDATE SET etag = excluded.etag, \
                     last_modified = excluded.last_modified, content_hash = excluded.content_hash, \
                     links_json = excluded.links_json, wiki_path = COALESCE(excluded.wiki_path, crawl_pages.wiki_path), \
                     last_seen_at = excluded.last_seen_at",
            )
            .bind(flow_id)
            .bind(url)
            .bind(&page.validators.etag)
            .bind(&page.validators.last_modified)
            .bind(page.content_hash.to_vec())
            .bind(links)
            .bind(wiki_paths.get(url))
            .execute(&mut *transaction)
            .await
            .map_err(|_| CrawlFlowRepositoryError::Storage)?;
        }
        transaction
            .commit()
            .await
            .map_err(|_| CrawlFlowRepositoryError::Storage)
    }
}

fn run_record_from_row(
    row: sqlx::sqlite::SqliteRow,
) -> Result<CrawlRunRecord, CrawlFlowRepositoryError> {
    Ok(CrawlRunRecord {
        id: row
            .try_get("id")
            .map_err(|_| CrawlFlowRepositoryError::Storage)?,
        flow_id: row
            .try_get("flow_id")
            .map_err(|_| CrawlFlowRepositoryError::Storage)?,
        trigger: row
            .try_get("trigger")
            .map_err(|_| CrawlFlowRepositoryError::Storage)?,
        status: row
            .try_get("status")
            .map_err(|_| CrawlFlowRepositoryError::Storage)?,
        queued_at: row
            .try_get("queued_at")
            .map_err(|_| CrawlFlowRepositoryError::Storage)?,
        started_at: row
            .try_get("started_at")
            .map_err(|_| CrawlFlowRepositoryError::Storage)?,
        finished_at: row
            .try_get("finished_at")
            .map_err(|_| CrawlFlowRepositoryError::Storage)?,
        stop_reason: row
            .try_get("stop_reason")
            .map_err(|_| CrawlFlowRepositoryError::Storage)?,
        changed: row
            .try_get::<i64, _>("changed")
            .map_err(|_| CrawlFlowRepositoryError::Storage)?
            .max(0) as usize,
        unchanged: row
            .try_get::<i64, _>("unchanged")
            .map_err(|_| CrawlFlowRepositoryError::Storage)?
            .max(0) as usize,
        failed: row
            .try_get::<i64, _>("failed")
            .map_err(|_| CrawlFlowRepositoryError::Storage)?
            .max(0) as usize,
        error: row
            .try_get("error")
            .map_err(|_| CrawlFlowRepositoryError::Storage)?,
    })
}

fn map_flow_error(_error: CrawlFlowError) -> CrawlFlowRepositoryError {
    CrawlFlowRepositoryError::Storage
}

pub mod site_auth;
#[cfg(test)]
mod tests;
