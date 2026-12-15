//! What a migration run reads from and what it reports.

use std::{collections::BTreeMap, path::Path};

/// Where the migration finds the data it moves: the orchestrator store, and the news database
/// (absent for an in-memory database).
pub(crate) struct MigrationSources<'a> {
    pub(crate) store_dir: &'a Path,
    pub(crate) news_db: Option<&'a Path>,
}

/// What one run did. `changes` counts every row or value the run rewrote, so zero means nothing
/// was left to move.
#[derive(Debug, Default)]
pub(crate) struct MigrationReport {
    pub(crate) models_created: usize,
    pub(crate) models_existing: usize,
    pub(crate) skipped: Vec<SkippedRow>,
    /// Legacy keys whose model ref another row already holds: an enabled row, or a lower-id one.
    pub(crate) duplicates: Vec<String>,
    /// Legacy keys whose `base_url` was dropped.
    pub(crate) base_url_dropped: Vec<String>,
    /// Legacy ref (`llm_<key>`) to its `gateway:` ref.
    pub(crate) ref_map: BTreeMap<String, String>,
    /// True when a ref outside the database could not be moved, so the legacy rows stay for the
    /// next run.
    pub(crate) retire_deferred: bool,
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
