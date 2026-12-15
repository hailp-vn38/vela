//! The refs that pin an account, as the account screen lists them. They are read from the same
//! places that the migration rewrites.

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

use async_trait::async_trait;
use serde_json::Value;
use sqlx::SqlitePool;

use super::files::AGENT_SETTINGS_FILE_NAME;
use crate::services::llm_gateway::{GatewayModels, GatewayPinSource, GatewayPinnedModel, ModelRef};

pub(crate) struct StoredPins {
    pool: SqlitePool,
    store_dir: PathBuf,
    news_db: Option<PathBuf>,
}

impl StoredPins {
    pub(crate) fn new(pool: SqlitePool, store_dir: PathBuf, news_db: Option<PathBuf>) -> Self {
        Self {
            pool,
            store_dir,
            news_db,
        }
    }
}

#[async_trait]
impl GatewayPinSource for StoredPins {
    async fn pinned_models(&self) -> Vec<GatewayPinnedModel> {
        let models = GatewayModels::new(Some(self.pool.clone()));
        let mut pinned = Vec::new();
        for reference in stored_gateway_refs(&self.pool, &self.store_dir, self.news_db.as_deref()).await {
            let Ok(model_ref) = ModelRef::parse(&reference) else {
                continue;
            };
            if model_ref.account().is_none() {
                continue;
            }
            let display_name = match models.get(&model_ref).await {
                Ok(Some(model)) => model.settings.display_name,
                _ => model_ref.to_string(),
            };
            pinned.push(GatewayPinnedModel {
                model_ref,
                display_name,
            });
        }
        pinned
    }
}

/// Every `gateway:` ref that the stored settings name, without the prefix, sorted and unique.
async fn stored_gateway_refs(pool: &SqlitePool, store_dir: &Path, news_db: Option<&Path>) -> BTreeSet<String> {
    let mut refs = BTreeSet::new();
    let rows: Vec<Option<String>> = sqlx::query_scalar(
        "SELECT orchestrator_llm_provider FROM background_settings \
         UNION ALL SELECT worker_llm_provider FROM background_settings \
         UNION ALL SELECT analysis_provider_ref FROM knowledge_processing_settings",
    )
    .fetch_all(pool)
    .await
    .unwrap_or_default();
    refs.extend(rows.into_iter().flatten());
    let bindings: Vec<String> = sqlx::query_scalar(
        "SELECT config_provider_key FROM template_provider_bindings WHERE provider_source = 'gateway'",
    )
    .fetch_all(pool)
    .await
    .unwrap_or_default();
    refs.extend(bindings.into_iter().map(|key| format!("gateway:{key}")));
    if let Some(raw) = std::fs::read_to_string(store_dir.join(AGENT_SETTINGS_FILE_NAME))
        .ok()
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
    {
        collect_strings(&raw, &mut refs);
    }
    if let Some(news) = news_db.filter(|path| path.is_file()) {
        refs.extend(news_llm_provider(news).await);
    }
    refs.into_iter()
        .filter_map(|reference| reference.strip_prefix("gateway:").map(str::to_owned))
        .collect()
}

fn collect_strings(value: &Value, refs: &mut BTreeSet<String>) {
    match value {
        Value::String(text) if text.starts_with("gateway:") => {
            refs.insert(text.clone());
        }
        Value::Array(items) => items.iter().for_each(|item| collect_strings(item, refs)),
        Value::Object(fields) => fields.values().for_each(|field| collect_strings(field, refs)),
        _ => {}
    }
}

async fn news_llm_provider(path: &Path) -> Option<String> {
    use sqlx::{ConnectOptions, sqlite::SqliteConnectOptions};
    let mut connection = SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(false)
        .connect()
        .await
        .ok()?;
    sqlx::query_scalar("SELECT value FROM settings WHERE key = 'llm_provider'")
        .fetch_optional(&mut connection)
        .await
        .ok()
        .flatten()
}
