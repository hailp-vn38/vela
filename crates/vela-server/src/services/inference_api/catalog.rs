//! The Pool Models exposed through the Inference API, reloaded when the providers table changes.

use super::InferenceError;
use crate::services::llm_gateway::{GatewayBinding, GatewayVendor, LlmGatewayHub};
use sqlx::SqlitePool;
use std::sync::{Arc, RwLock};

#[derive(Clone, Debug)]
pub struct ApiModel {
    /// `<vendor>/<model>`, the id a client sends as `model`.
    pub model_id: String,
    pub vendor: GatewayVendor,
    pub created_at: i64,
}

/// A cheap fingerprint of the llm providers. Changes when a row is added, removed, enabled or
/// disabled, or revised through the gateway.
type Version = (i64, i64, i64, i64);

#[derive(Default)]
pub(super) struct CatalogCache {
    snapshot: RwLock<Option<(Version, Arc<Vec<ApiModel>>)>>,
}

impl CatalogCache {
    pub(super) async fn models(
        &self,
        pool: &SqlitePool,
        hub: &LlmGatewayHub,
    ) -> Result<Arc<Vec<ApiModel>>, InferenceError> {
        let version = load_version(pool).await?;
        let cached = self
            .snapshot
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        if let Some((cached_version, models)) = cached
            && cached_version == version
        {
            return Ok(models);
        }
        let models = Arc::new(load_models(hub).await?);
        *self.snapshot.write().unwrap_or_else(|p| p.into_inner()) =
            Some((version, Arc::clone(&models)));
        Ok(models)
    }
}

async fn load_version(pool: &SqlitePool) -> Result<Version, InferenceError> {
    sqlx::query_as(
        "SELECT \
            COUNT(*), \
            COALESCE(MAX(revision), 0), \
            COALESCE(MAX(updated_at), 0), \
            COALESCE(SUM(enabled), 0) \
         FROM providers WHERE type = 'llm'",
    )
    .fetch_one(pool)
    .await
    .map_err(|_| InferenceError::Internal)
}

async fn load_models(hub: &LlmGatewayHub) -> Result<Vec<ApiModel>, InferenceError> {
    let views = hub
        .load_pool_models(None)
        .await
        .map_err(|_| InferenceError::Internal)?;
    Ok(views
        .into_iter()
        .filter(|view| view.enabled)
        .filter(|view| matches!(view.gateway_binding, GatewayBinding::Pool(_)))
        .filter(|view| view.tags.iter().any(|tag| tag == "chat"))
        .map(|view| ApiModel {
            model_id: format!("{}/{}", view.vendor.as_str(), view.model),
            vendor: view.vendor,
            created_at: view.created_at,
        })
        .collect())
}
