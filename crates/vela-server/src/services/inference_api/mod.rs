//! Inference API: the deep module behind `/v1` and the Inference API Admin surface.
//!
//! Callers authenticate with an Inference API Key, list the Pool Models that are exposed and
//! resolve a requested model name to one of them. `run` comes later.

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

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InferenceError {
    InvalidApiKey,
    ModelNotFound,
    /// The bare name matches several models. Holds their API Model Ids, sorted.
    AmbiguousModel(Vec<String>),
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

    /// Resolves a requested model name, trying in order: an exact alias, an exact
    /// `vendor/model`, then a bare model name that matches exactly one model.
    pub async fn resolve(&self, requested: &str) -> Result<ApiModel, InferenceError> {
        let models = self.models().await?;
        resolve_in(&models, requested)
    }

    /// Drops the key cache; the next request reloads it. Call after any committed key mutation.
    pub async fn invalidate_keys(&self) {
        if let Some(pool) = &self.pool {
            self.keys.invalidate(pool).await;
        }
    }
}

fn resolve_in(models: &[ApiModel], requested: &str) -> Result<ApiModel, InferenceError> {
    if let Some(model) = models
        .iter()
        .find(|model| model.alias.as_deref() == Some(requested))
    {
        return Ok(model.clone());
    }
    if let Some(model) = models.iter().find(|model| model.model_id == requested) {
        return Ok(model.clone());
    }
    let mut matches: Vec<&ApiModel> = models
        .iter()
        .filter(|model| model.model == requested)
        .collect();
    match matches.len() {
        0 => Err(InferenceError::ModelNotFound),
        1 => Ok(matches.remove(0).clone()),
        _ => {
            let mut ids: Vec<String> = matches.iter().map(|m| m.model_id.clone()).collect();
            ids.sort();
            Err(InferenceError::AmbiguousModel(ids))
        }
    }
}
