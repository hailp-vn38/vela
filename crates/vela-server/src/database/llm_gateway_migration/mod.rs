//! Moves the legacy gateway rows to `llm_gateway_models` and the LLM provider refs that name them
//! to `gateway:<model ref>`. It runs at startup and after a backup import. A second run changes
//! nothing (G4), and a row that cannot be converted is reported and left as it was.

mod files;
mod legacy;
mod legacy_config;
mod models;
mod pins;
mod refs;
mod retire;
mod usage;

#[cfg(test)]
mod tests;

pub(crate) use files::rewrite_refs_in_json;
pub(crate) use legacy_config::legacy_llm_instance_error;
pub(crate) use pins::StoredPins;

use std::{collections::BTreeMap, path::Path};

use sqlx::SqlitePool;

use crate::config::LlmInstanceConfig;

/// Where the migration finds the data it moves: the orchestrator store, the news database (absent
/// for an in-memory database), and the `llm` instances of the config file.
pub(crate) struct MigrationSources<'a> {
    pub(crate) store_dir: &'a Path,
    pub(crate) news_db: Option<&'a Path>,
    pub(crate) llm_instances: &'a BTreeMap<String, LlmInstanceConfig>,
}

/// What one run did. `changes` counts every row or value the run rewrote, so zero means nothing
/// was left to move.
#[derive(Debug, Default)]
pub(crate) struct MigrationReport {
    pub(crate) models_created: usize,
    pub(crate) models_existing: usize,
    pub(crate) skipped: Vec<SkippedRow>,
    /// Legacy keys whose model ref another, lower-id row already holds.
    pub(crate) duplicates: Vec<String>,
    /// Legacy keys whose `base_url` was dropped.
    pub(crate) base_url_dropped: Vec<String>,
    /// Legacy ref (`llm_<key>` or `config:llm:<key>`) to its `gateway:` ref.
    pub(crate) ref_map: BTreeMap<String, String>,
    pub(crate) changes: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SkippedRow {
    pub(crate) key: String,
    pub(crate) reason: String,
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum MigrationError {
    #[error("llm gateway migration database error: {0}")]
    Database(#[from] sqlx::Error),
}

pub(crate) async fn migrate(
    pool: &SqlitePool,
    sources: &MigrationSources<'_>,
) -> Result<MigrationReport, MigrationError> {
    let mut report = MigrationReport::default();
    let accounts = legacy::account_vendors(pool).await?;
    let collected = legacy::collect(pool, sources.llm_instances, &accounts).await?;
    for skipped in &collected.skipped {
        tracing::warn!(
            legacy_ref = %skipped.key,
            reason = %skipped.reason,
            "llm gateway migration left a row unchanged"
        );
    }
    report.skipped = collected.skipped;
    models::write_models(pool, collected.rows, &mut report).await?;
    report.changes += refs::rewrite_database_refs(pool, &report.ref_map).await?;
    report.changes += usage::canonicalize_inference_usage(pool).await?;
    report.changes += usage::merge_llm_usage(pool, &report.ref_map).await?;
    report.changes += files::rewrite_agent_settings(sources.store_dir, &report.ref_map);
    report.changes +=
        files::rewrite_orchestrator_runs(sources.store_dir, &report.ref_map).await;
    report.changes += files::rewrite_news_settings(sources.news_db, &report.ref_map).await;
    report.changes += retire::retire_converted_rows(pool, &report.ref_map).await?;
    Ok(report)
}
