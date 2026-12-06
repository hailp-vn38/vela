//! Single-owner SQLite storage for orchestration state.
mod owner_lock;

use std::path::Path;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePool, SqlitePoolOptions};
use crate::error::OrchestratorError;
use owner_lock::OwnerLock;

pub(crate) struct SessionStore {
    pub(crate) pool: SqlitePool,
    _owner: OwnerLock,
}

impl SessionStore {
    pub(crate) async fn open(dir: &Path) -> Result<Self, OrchestratorError> {
        std::fs::create_dir_all(dir).map_err(|e| OrchestratorError::storage("create store directory", &e))?;
        let owner = OwnerLock::acquire(&dir.join("owner.lock"))?;
        let options = SqliteConnectOptions::new()
            .filename(dir.join("orchestrator.db"))
            .create_if_missing(true)
            .foreign_keys(true)
            .journal_mode(SqliteJournalMode::Wal);
        let pool = SqlitePoolOptions::new().connect_with(options).await
            .map_err(|e| OrchestratorError::storage("open database", &e))?;
        sqlx::migrate!("./migrations").run(&pool).await
            .map_err(|e| OrchestratorError::storage("migrate database", &e))?;
        Ok(Self { pool, _owner: owner })
    }
}
