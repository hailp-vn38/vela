//! The gateway models exposed through the Inference API: the enabled `llm_gateway_models` rows
//! tagged `chat`. A snapshot is reused until a row or an alias changes.

use super::InferenceError;
use llm_gateway::{GatewayModel, GatewayModels, GatewayVendor};
use sqlx::SqlitePool;
use std::collections::{HashMap, hash_map::DefaultHasher};
use std::hash::{Hash, Hasher};
use std::sync::{Arc, RwLock};

#[derive(Clone, Debug)]
pub struct ApiModel {
    /// Canonical `<code>/<model>`, the id a client sends as `model`.
    pub model_id: String,
    /// The API Model Alias of this model, if one is set.
    pub alias: Option<String>,
    pub vendor: GatewayVendor,
    /// The upstream model name.
    pub model: String,
    pub display_name: String,
    pub tags: Vec<String>,
    pub created_at: i64,
    /// The `llm_gateway_models` row this entry was read from.
    pub row: GatewayModel,
}

/// Fingerprint of the rows and the aliases. Hashing the whole row catches raw SQL edits too.
type Version = u64;

#[derive(Default)]
pub(super) struct CatalogCache {
    snapshot: RwLock<Option<(Version, Arc<Vec<ApiModel>>)>>,
}

impl CatalogCache {
    pub(super) async fn models(
        &self,
        pool: &SqlitePool,
    ) -> Result<Arc<Vec<ApiModel>>, InferenceError> {
        let rows = GatewayModels::new(Some(pool.clone()))
            .list()
            .await
            .map_err(|_| InferenceError::Internal)?;
        let aliases = crate::database::inference_api::caches::aliases(pool)
            .await
            .map_err(|_| InferenceError::Internal)?;
        let version = fingerprint(&rows, &aliases);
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
        let models = Arc::new(build(rows, aliases));
        *self.snapshot.write().unwrap_or_else(|p| p.into_inner()) =
            Some((version, Arc::clone(&models)));
        Ok(models)
    }
}

fn fingerprint(rows: &[GatewayModel], aliases: &[(String, String)]) -> Version {
    let mut hasher = DefaultHasher::new();
    format!("{rows:?}{aliases:?}").hash(&mut hasher);
    hasher.finish()
}

fn build(rows: Vec<GatewayModel>, aliases: Vec<(String, String)>) -> Vec<ApiModel> {
    let aliases: HashMap<String, String> = aliases.into_iter().collect();
    rows.into_iter()
        .filter(|row| row.settings.enabled && row.settings.tags.iter().any(|tag| tag == "chat"))
        .map(|row| {
            let model_ref = &row.settings.model_ref;
            let model_id = model_ref.to_string();
            ApiModel {
                alias: aliases.get(&model_id).cloned(),
                vendor: model_ref.vendor(),
                model: model_ref.model().to_owned(),
                display_name: row.settings.display_name.clone(),
                tags: row.settings.tags.clone(),
                created_at: row.created_at,
                model_id,
                row,
            }
        })
        .collect()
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
