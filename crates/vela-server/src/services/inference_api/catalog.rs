//! The Pool Models exposed through the Inference API, reloaded when the providers table or the
//! alias table changes.

use super::InferenceError;
use crate::services::llm_gateway::{GatewayBinding, GatewayVendor, LlmGatewayHub};
use sqlx::SqlitePool;
use std::collections::{HashMap, hash_map::DefaultHasher};
use std::hash::{Hash, Hasher};
use std::sync::{Arc, RwLock};

#[derive(Clone, Debug)]
pub struct ApiModel {
    /// `<vendor>/<model>`, the id a client sends as `model`.
    pub model_id: String,
    /// The API Model Alias of this Pool Model, if one is set.
    pub alias: Option<String>,
    pub vendor: GatewayVendor,
    /// The bare model name, without the vendor prefix.
    pub model: String,
    pub provider_id: i64,
    pub provider_key: String,
    pub display_name: String,
    pub tags: Vec<String>,
    pub created_at: i64,
}

/// Fingerprint of the llm providers and the aliases. Tags and gateway binding live in
/// `config_json`, so the hash covers the whole row. That catches raw SQL edits that skip the
/// gateway's revision bump. Alias rows are hashed too, so alias mutations need no hook.
type Version = u64;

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
        let models = Arc::new(load_models(pool, hub).await?);
        *self.snapshot.write().unwrap_or_else(|p| p.into_inner()) =
            Some((version, Arc::clone(&models)));
        Ok(models)
    }
}

async fn load_version(pool: &SqlitePool) -> Result<Version, InferenceError> {
    let providers: String = sqlx::query_scalar(
        "SELECT COALESCE(group_concat(key || ':' || revision || ':' || enabled || ':' || config_json, char(10)), '') \
         FROM (SELECT key, revision, enabled, config_json FROM providers WHERE type = 'llm' ORDER BY key)",
    )
    .fetch_one(pool)
    .await
    .map_err(|_| InferenceError::Internal)?;
    let aliases: String = sqlx::query_scalar(
        "SELECT COALESCE(group_concat(alias || ':' || provider_id || ':' || created_at, char(10)), '') \
         FROM (SELECT alias, provider_id, created_at FROM inference_api_aliases ORDER BY alias)",
    )
    .fetch_one(pool)
    .await
    .map_err(|_| InferenceError::Internal)?;
    let mut hasher = DefaultHasher::new();
    providers.hash(&mut hasher);
    aliases.hash(&mut hasher);
    Ok(hasher.finish())
}

async fn load_models(
    pool: &SqlitePool,
    hub: &LlmGatewayHub,
) -> Result<Vec<ApiModel>, InferenceError> {
    let aliases: HashMap<i64, String> =
        sqlx::query_as::<_, (i64, String)>("SELECT provider_id, alias FROM inference_api_aliases")
            .fetch_all(pool)
            .await
            .map_err(|_| InferenceError::Internal)?
            .into_iter()
            .collect();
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
            alias: aliases.get(&view.id).cloned(),
            vendor: view.vendor,
            model: view.model,
            provider_id: view.id,
            provider_key: view.provider_key,
            display_name: view.display_name,
            tags: view.tags,
            created_at: view.created_at,
        })
        .collect())
}

/// `^[a-z0-9][a-z0-9._-]{0,63}$`. An API Model Id always contains `/`, so an alias can never
/// equal one.
pub(crate) fn valid_alias(alias: &str) -> bool {
    let mut chars = alias.chars();
    let first_ok = matches!(chars.next(), Some(c) if c.is_ascii_lowercase() || c.is_ascii_digit());
    first_ok
        && alias.len() <= 64
        && chars
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '_' | '-'))
}
