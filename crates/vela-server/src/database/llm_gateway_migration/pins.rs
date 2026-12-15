//! The provider refs that pin an account. The account screen lists them and the account delete
//! guard counts them. Stored settings name the migrated refs; enabled legacy rows still bind an
//! account until issue 09 removes the adapter. A migrated row is disabled, so it is not counted twice.

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

use async_trait::async_trait;
use serde_json::Value;
use sqlx::SqlitePool;

use super::files::AGENT_SETTINGS_FILE_NAME;
use crate::providers::gateway_model::{GATEWAY_PREFIX, gateway_model_key};
use llm_gateway::{GatewayModels, GatewayPin, GatewayPinSource, ModelRef};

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
    async fn pins(&self) -> Vec<GatewayPin> {
        let models = GatewayModels::new(Some(self.pool.clone()));
        let mut pins = Vec::new();
        let refs = stored_gateway_refs(&self.pool, &self.store_dir, self.news_db.as_deref()).await;
        for reference in refs {
            let Ok(model_ref) = ModelRef::parse(&reference) else {
                continue;
            };
            let Some(account_key) = model_ref.account().map(str::to_owned) else {
                continue;
            };
            let display_name = match models.get(&model_ref).await {
                Ok(Some(model)) => model.settings.display_name,
                _ => model_ref.to_string(),
            };
            pins.push(GatewayPin {
                account_key,
                provider_key: gateway_model_key(&model_ref),
                display_name,
            });
        }
        pins.extend(legacy_account_rows(&self.pool).await);
        pins
    }
}

/// Every `gateway:` ref that the stored settings name, without the prefix, sorted and unique.
async fn stored_gateway_refs(
    pool: &SqlitePool,
    store_dir: &Path,
    news_db: Option<&Path>,
) -> BTreeSet<String> {
    let mut refs = BTreeSet::new();
    let settings: Vec<Option<String>> = sqlx::query_scalar(
        "SELECT orchestrator_llm_provider FROM background_settings \
         UNION ALL SELECT worker_llm_provider FROM background_settings \
         UNION ALL SELECT analysis_provider_ref FROM knowledge_processing_settings",
    )
    .fetch_all(pool)
    .await
    .unwrap_or_default();
    refs.extend(settings.into_iter().flatten());
    let bindings: Vec<String> = sqlx::query_scalar(
        "SELECT config_provider_key FROM template_provider_bindings WHERE provider_source = 'gateway'",
    )
    .fetch_all(pool)
    .await
    .unwrap_or_default();
    refs.extend(bindings.into_iter().map(|key| format!("{GATEWAY_PREFIX}{key}")));
    if let Some(raw) = std::fs::read_to_string(store_dir.join(AGENT_SETTINGS_FILE_NAME))
        .ok()
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
    {
        collect_gateway_strings(&raw, &mut refs);
    }
    if let Some(news) = news_db.filter(|path| path.is_file()) {
        refs.extend(news_llm_provider(news).await);
    }
    refs.into_iter()
        .filter_map(|reference| reference.strip_prefix(GATEWAY_PREFIX).map(str::to_owned))
        .collect()
}

fn collect_gateway_strings(value: &Value, refs: &mut BTreeSet<String>) {
    match value {
        Value::String(text) if text.starts_with(GATEWAY_PREFIX) => {
            refs.insert(text.clone());
        }
        Value::Array(items) => items
            .iter()
            .for_each(|item| collect_gateway_strings(item, refs)),
        Value::Object(fields) => fields
            .values()
            .for_each(|field| collect_gateway_strings(field, refs)),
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

/// Enabled legacy `providers` rows that still bind an account, with their own key and name.
async fn legacy_account_rows(pool: &SqlitePool) -> Vec<GatewayPin> {
    let rows: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT key, name, config_json FROM providers WHERE type = 'llm' AND enabled = 1",
    )
    .fetch_all(pool)
    .await
    .unwrap_or_default();
    rows.into_iter()
        .filter_map(|(key, name, config_json)| {
            let value: Value = serde_json::from_str(&config_json).ok()?;
            let binding = value.get("gateway_binding")?.as_str()?;
            let account_key = binding.trim().strip_prefix("account:")?.to_owned();
            Some(GatewayPin {
                account_key,
                provider_key: key,
                display_name: name,
            })
        })
        .collect()
}
