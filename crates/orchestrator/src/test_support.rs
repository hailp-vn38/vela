//! Test-only access to storage lifecycle while the public runtime is being built.
use crate::{error::OrchestratorError, store::SessionStore};
use std::path::Path;

mod clock;
pub use clock::FakeClock;
mod scripted;
pub use crate::artifact::ArtifactFault;
pub use crate::feed::FeedFault;
pub use scripted::ScriptedGateway;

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

/// Drives the commit-then-publish path: events come only from rows visible in SQLite.
pub struct EmitterProbe {
    store: SessionStore,
    feed: crate::feed::ExecutionFeed,
    emitter: crate::feed::Emitter,
}

impl EmitterProbe {
    pub async fn open(path: &Path) -> Result<Self, OrchestratorError> {
        let store = SessionStore::open(path).await?;
        let feed = crate::feed::ExecutionFeed::new(8, 1024, Vec::new());
        let emitter = crate::feed::Emitter::new(feed.clone(), store.clone());
        Ok(Self {
            store,
            feed,
            emitter,
        })
    }

    pub fn subscribe(&self, root: &str) -> crate::Subscription {
        self.feed.subscribe(root)
    }

    /// Inserts a session in a transaction, then publishes as the runtime does after the
    /// transaction ends. `commit == false` rolls back.
    pub async fn insert_session_and_publish(&self, id: &str, commit: bool) {
        let mut tx = self.store.pool.begin().await.unwrap();
        sqlx::query("INSERT INTO sessions (id, agent_id) VALUES (?1, 'agent')")
            .bind(id)
            .execute(&mut *tx)
            .await
            .unwrap();
        if commit {
            tx.commit().await.unwrap();
        } else {
            tx.rollback().await.unwrap();
        }
        self.emitter
            .committed_session(id, None, "test", serde_json::Value::Null)
            .await;
    }

    pub fn close(&self) {
        self.feed.close();
    }
}
