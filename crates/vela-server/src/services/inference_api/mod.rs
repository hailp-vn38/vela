//! Inference API: the deep module behind `/v1` and the Inference API Admin surface.
//!
//! Callers authenticate with an Inference API Key and list the Pool Models that are exposed.
//! Ticket 04 scope: `authenticate`, `models`, `invalidate_keys`. `resolve` and `run` come later.

pub(crate) mod catalog;
pub(crate) mod keys;

use crate::services::llm_gateway::LlmGatewayHub;
use catalog::{ApiModel, CatalogCache};
use keys::KeyCache;
use sqlx::SqlitePool;
use std::sync::Arc;

/// The key that authenticated a request. Attached to the request by the HTTP layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Caller {
    pub key_id: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InferenceError {
    InvalidApiKey,
    ModelNotFound,
    Internal,
}

pub struct InferenceApi {
    pool: Option<SqlitePool>,
    hub: Arc<LlmGatewayHub>,
    keys: KeyCache,
    catalog: CatalogCache,
}

impl InferenceApi {
    pub fn new(pool: Option<SqlitePool>, hub: Arc<LlmGatewayHub>) -> Self {
        Self {
            pool,
            hub,
            keys: KeyCache::default(),
            catalog: CatalogCache::default(),
        }
    }

    fn pool(&self) -> Result<&SqlitePool, InferenceError> {
        self.pool.as_ref().ok_or(InferenceError::Internal)
    }

    pub async fn authenticate(&self, bearer: &str) -> Result<Caller, InferenceError> {
        let key_id = self.keys.lookup(self.pool()?, bearer).await?;
        Ok(Caller { key_id })
    }

    pub async fn models(&self) -> Result<Vec<ApiModel>, InferenceError> {
        let models = self.catalog.models(self.pool()?, &self.hub).await?;
        Ok(models.as_ref().clone())
    }

    /// Drops the key cache; the next request reloads it. Call after any committed key mutation.
    pub async fn invalidate_keys(&self) {
        if let Some(pool) = &self.pool {
            self.keys.invalidate(pool).await;
        }
    }
}
