//! Inference API: the deep module behind `/v1` and the Inference API Admin surface.
//!
//! Callers authenticate with an Inference API Key, list the gateway models that are exposed,
//! resolve a requested model name to one of them and run a call through it.

pub(crate) mod catalog;
pub(crate) mod invoke;
pub(crate) mod keys;
mod source;
pub(crate) mod stream;
pub(crate) mod usage;

pub use source::ModelProviderSource;

use crate::database::Database;
use crate::providers::ProviderBuildContext;
use crate::providers::llm::LlmError;
use crate::services::llm_gateway::{LlmGatewayHub, ModelRef};
use crate::services::llm_usage::UsageFlushWorker;
use catalog::{ApiModel, CatalogCache};
use keys::KeyCache;
use source::GatewayModelSource;
use sqlx::SqlitePool;
use std::sync::{Arc, OnceLock};
use tokio_util::sync::CancellationToken;
use usage::InferenceUsageLedger;

/// The key that authenticated a request. Attached to the request by the HTTP layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Caller {
    pub key_id: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InferenceError {
    InvalidApiKey,
    ModelNotFound,
    /// The body is not valid JSON or a field has the wrong shape. `param` names the field.
    InvalidRequest {
        param: Option<&'static str>,
    },
    /// A parameter, content part or tool this API does not support.
    Unsupported {
        code: &'static str,
        param: Option<&'static str>,
    },
    RequestTooLarge,
    /// No model capacity or provider not ready. Retryable.
    Unavailable,
    RateLimited {
        retry_after_secs: Option<u64>,
    },
    Upstream(LlmError),
    Internal,
}

pub struct InferenceApi {
    database: Option<Database>,
    keys: KeyCache,
    catalog: CatalogCache,
    usage: Option<Arc<InferenceUsageLedger>>,
    // Dropping the worker aborts its flush loop, so the handle lives as long as the API does.
    _usage_flush: Option<UsageFlushWorker>,
    /// Builds the provider of each call. Production builds it from the model's row; a test attaches
    /// its own through `attach_model_source`.
    default_source: Arc<dyn ModelProviderSource>,
    source: OnceLock<Arc<dyn ModelProviderSource>>,
}

impl InferenceApi {
    pub fn new(
        database: Option<Database>,
        hub: Arc<LlmGatewayHub>,
        stopping: CancellationToken,
    ) -> Self {
        let usage = database
            .clone()
            .map(|database| Arc::new(InferenceUsageLedger::new(database)));
        let usage_flush = usage
            .as_ref()
            .map(|ledger| ledger.start_flush_worker(stopping));
        Self {
            database,
            keys: KeyCache::default(),
            catalog: CatalogCache::default(),
            usage,
            _usage_flush: usage_flush,
            default_source: Arc::new(GatewayModelSource::new(ProviderBuildContext::from_hub(&hub))),
            source: OnceLock::new(),
        }
    }

    /// Replaces the provider source. Only the first attach takes effect.
    pub(crate) fn attach_model_source(&self, source: Arc<dyn ModelProviderSource>) {
        let _ = self.source.set(source);
    }

    fn model_source(&self) -> &dyn ModelProviderSource {
        self.source.get().unwrap_or(&self.default_source).as_ref()
    }

    fn pool(&self) -> Result<&SqlitePool, InferenceError> {
        self.database
            .as_ref()
            .map(Database::pool)
            .ok_or(InferenceError::Internal)
    }

    pub async fn authenticate(&self, bearer: &str) -> Result<Caller, InferenceError> {
        let key_id = self.keys.lookup(self.pool()?, bearer).await?;
        Ok(Caller { key_id })
    }

    pub async fn models(&self) -> Result<Vec<ApiModel>, InferenceError> {
        let models = self.catalog.models(self.pool()?).await?;
        Ok(models.as_ref().clone())
    }

    /// Resolves a requested model name: first an exact alias, then a model ref in any spelling
    /// (`cx/…`, `openai_codex/…`) that the catalog exposes. A ref with `@account` is not exposed.
    pub async fn resolve(&self, requested: &str) -> Result<ApiModel, InferenceError> {
        let models = self.models().await?;
        resolve_in(&models, requested)
    }

    /// Drops the key cache; the next request reloads it. Call after any committed key mutation.
    pub async fn invalidate_keys(&self) {
        if let Some(database) = &self.database {
            self.keys.invalidate(database.pool()).await;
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
    let model_ref = ModelRef::parse(requested).map_err(|_| InferenceError::ModelNotFound)?;
    if model_ref.account().is_some() {
        return Err(InferenceError::ModelNotFound);
    }
    let canonical = model_ref.to_string();
    models
        .iter()
        .find(|model| model.model_id == canonical)
        .cloned()
        .ok_or(InferenceError::ModelNotFound)
}
