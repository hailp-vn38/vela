//! Test-only access to storage lifecycle while the public runtime is being built.
use crate::{error::OrchestratorError, store::SessionStore};
use std::path::Path;

pub struct StoreProbe(SessionStore);

impl StoreProbe {
    pub async fn open(path: &Path) -> Result<Self, OrchestratorError> {
        SessionStore::open(path).await.map(Self)
    }

    pub async fn migration_count(&self) -> Result<i64, sqlx::Error> {
        sqlx::query_scalar("SELECT count(*) FROM _sqlx_migrations")
            .fetch_one(&self.0.pool)
            .await
    }
}
