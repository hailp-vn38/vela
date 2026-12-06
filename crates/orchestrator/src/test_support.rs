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

/// Drives the same bounded feed used by the runtime for behavioral tests.
pub struct FeedProbe(crate::feed::ExecutionFeed);

impl FeedProbe {
    pub fn new(capacity: usize) -> Self {
        Self(crate::feed::ExecutionFeed::new(capacity, 1024, Vec::new()))
    }

    pub fn with_secrets(capacity: usize, secrets: Vec<String>) -> Self {
        Self(crate::feed::ExecutionFeed::new(capacity, 1024, secrets))
    }

    pub fn subscribe(&self, root: &str) -> crate::Subscription {
        self.0.subscribe(root)
    }

    pub fn close(&self) {
        self.0.close();
    }

    pub fn publish(&self, root: &str) {
        self.publish_payload(root, serde_json::Value::Null);
    }

    pub fn publish_payload(&self, root: &str, payload: serde_json::Value) {
        self.0.ephemeral(root, root, None, "test", payload);
    }
}

/// Feeds preview fragments through the production redaction filter.
pub struct DeltaProbe(crate::feed::DeltaFilter);

impl DeltaProbe {
    pub fn from_feed(feed: &FeedProbe) -> Self {
        Self(feed.0.delta_filter())
    }
    pub fn push(&mut self, fragment: &str) -> String {
        self.0.push(fragment)
    }
    pub fn flush(&mut self) -> String {
        self.0.flush()
    }
}
