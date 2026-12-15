//! Fixtures shared by the migration tests: a migrated database, legacy rows, and the rows the
//! migration leaves behind.

use std::{collections::BTreeMap, path::Path};

use serde_json::json;
use sqlx::SqlitePool;

use super::super::MigrationSources;
use crate::{
    config::{DatabaseConfig, LlmInstanceConfig},
    database::Database,
};

pub(super) const GEMINI: &str = r#"{"gateway_binding":"pool:gemini","model":"gemini-3.8-flash-tiered","timeout_ms":60000,"max_tokens":65000,"context_limit_tokens":1000000,"reasoning_effort":"medium","temperature_percent":70,"tags":["chat","reasoning","vision"]}"#;

pub(super) const COPILOT: &str = r#"{"gateway_binding":"pool:github_copilot","model":"gpt-4o-mini","timeout_ms":60000,"max_tokens":8000,"context_limit_tokens":200000,"tags":["chat"]}"#;

pub(super) const MUSE_ALL: &str = r#"{"gateway_binding":"pool:muse","model":"muse-all","timeout_ms":300000,"max_tokens":120000,"tags":["chat","vision","image","video"]}"#;

pub(super) const MUSE_ALL_DUPLICATE: &str = r#"{"gateway_binding":"pool:muse","model":"muse-all","timeout_ms":300000,"account_concurrency":4,"reasoning_effort":"high","cdp_port":1025,"headless":true}"#;

pub(super) async fn database() -> Database {
    Database::connect(&DatabaseConfig {
        url: "sqlite::memory:".into(),
        max_connections: 1,
        ..Default::default()
    })
    .await
    .expect("database with migrations")
}

pub(super) async fn seed_provider(pool: &SqlitePool, id: i64, key: &str, name: &str, adapter: &str, config: &str) {
    sqlx::query(
        "INSERT INTO providers (id, key, name, type, adapter, config_json, enabled, revision, created_at, updated_at) \
         VALUES (?, ?, ?, 'llm', ?, ?, 1, 1, 1, 1)",
    )
    .bind(id)
    .bind(key)
    .bind(name)
    .bind(adapter)
    .bind(config)
    .execute(pool)
    .await
    .expect("provider row");
}

pub(super) async fn seed_account(pool: &SqlitePool, account_key: &str, vendor: &str) {
    sqlx::query(
        "INSERT INTO llm_gateway_accounts (account_key, vendor, label, credential_json, enabled, priority, status, created_at, updated_at) \
         VALUES (?, ?, 'label', '{}', 1, 100, 'active', 1, 1)",
    )
    .bind(account_key)
    .bind(vendor)
    .execute(pool)
    .await
    .expect("account row");
}

pub(super) fn sources<'a>(
    store: &'a Path,
    news: Option<&'a Path>,
    instances: &'a BTreeMap<String, LlmInstanceConfig>,
) -> MigrationSources<'a> {
    MigrationSources {
        store_dir: store,
        news_db: news,
        llm_instances: instances,
    }
}

pub(super) async fn model_row(pool: &SqlitePool, model_ref: &str) -> Option<(String, i64, String)> {
    sqlx::query_as(
        "SELECT display_name, enabled, tags_json FROM llm_gateway_models WHERE model_ref = ?",
    )
    .bind(model_ref)
    .fetch_optional(pool)
    .await
    .expect("model query")
}

pub(super) async fn provider_count(pool: &SqlitePool, key: &str) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM providers WHERE key = ?")
        .bind(key)
        .fetch_one(pool)
        .await
        .expect("provider count")
}

pub(super) async fn provider_enabled(pool: &SqlitePool, key: &str) -> i64 {
    sqlx::query_scalar("SELECT enabled FROM providers WHERE key = ?")
        .bind(key)
        .fetch_one(pool)
        .await
        .expect("provider enabled")
}

/// Every stored text that the migration may change, as one comparable list.

pub(super) async fn snapshot(pool: &SqlitePool, store: &Path) -> Vec<String> {
    let mut lines = Vec::new();
    for sql in [
        "SELECT quote(model_ref)||'|'||quote(display_name)||'|'||quote(enabled)||'|'||quote(tags_json)||'|'||quote(max_total_ms) FROM llm_gateway_models ORDER BY model_ref",
        "SELECT quote(key)||'|'||quote(enabled) FROM providers ORDER BY key",
        "SELECT quote(orchestrator_llm_provider)||'|'||quote(worker_llm_provider) FROM background_settings",
        "SELECT quote(analysis_provider_ref) FROM knowledge_processing_settings",
        "SELECT quote(provider_source)||'|'||quote(provider_id)||'|'||quote(config_provider_key) FROM template_provider_bindings ORDER BY id",
        "SELECT quote(alias)||'|'||quote(model_ref) FROM inference_api_aliases ORDER BY alias",
        "SELECT quote(model_id)||'|'||quote(requests) FROM inference_api_usage_hourly ORDER BY model_id",
        "SELECT quote(provider_key)||'|'||quote(provider_id)||'|'||quote(model)||'|'||quote(requests) FROM llm_usage_hourly ORDER BY provider_key, model",
    ] {
        let rows: Vec<String> = sqlx::query_scalar(sql)
            .fetch_all(pool)
            .await
            .expect("snapshot query");
        lines.extend(rows);
    }
    lines.push(std::fs::read_to_string(store.join("agent_settings.json")).unwrap_or_default());
    lines
}

/// Providers, settings and usage as the server stores them before the migration runs.

pub(super) async fn seed_legacy(pool: &SqlitePool, store: &Path) {
    seed_provider(pool, 12, "llm_cop", "Copilot", "llm_gateway", COPILOT).await;
    seed_provider(pool, 16, "llm_gem", "Gemini 3.8 Flash", "llm_gateway", GEMINI).await;
    seed_provider(pool, 20, "llm_mu1", "Muse All", "llm_gateway", MUSE_ALL).await;
    seed_provider(pool, 21, "llm_mu2", "Muse", "llm_gateway", MUSE_ALL_DUPLICATE).await;
    seed_provider(pool, 22, "llm_plain", "DeepSeek", "openai", r#"{"base_url":"https://x.example/v1","model":"deepseek","tags":["chat"]}"#).await;
    sqlx::query("UPDATE background_settings SET orchestrator_llm_provider = 'llm_gem', worker_llm_provider = 'config:llm:cfg_gw' WHERE singleton = 1")
        .execute(pool)
        .await
        .expect("background settings");
    sqlx::query("UPDATE knowledge_processing_settings SET analysis_provider_ref = 'llm_gem' WHERE singleton = 1")
        .execute(pool)
        .await
        .expect("knowledge settings");
    sqlx::query("INSERT INTO agent_templates (id, key, name, language, prompt, enabled, revision, created_at, updated_at) VALUES (1, 'tpl', 'Template', 'vi', 'prompt', 1, 1, 1, 1)")
        .execute(pool)
        .await
        .expect("template");
    sqlx::query("INSERT INTO template_provider_bindings (template_id, provider_type, provider_source, provider_id, created_at, updated_at) VALUES (1, 'llm', 'database', 16, 1, 1)")
        .execute(pool)
        .await
        .expect("template binding");
    sqlx::query("INSERT INTO inference_api_keys (id, name, key_prefix, key_hash, enabled, revision, created_at, updated_at) VALUES (1, 'k', 'p', 'h', 1, 1, 1, 1)")
        .execute(pool)
        .await
        .expect("api key");
    sqlx::query("INSERT INTO inference_api_aliases (alias, provider_id, created_at) VALUES ('new', 16, 1)")
        .execute(pool)
        .await
        .expect("alias");
    sqlx::query("INSERT INTO inference_api_usage_hourly (api_key_id, model_id, hour_start, requests) VALUES (1, 'github_copilot/gpt-4o-mini', 100, 4)")
        .execute(pool)
        .await
        .expect("api usage");
    sqlx::query("INSERT INTO llm_usage_hourly (provider_key, provider_id, model, source, hour_start, requests) VALUES ('llm_gem', 16, 'gemini-3.8-flash-tiered', 'agent', 100, 7)")
        .execute(pool)
        .await
        .expect("llm usage");
    std::fs::create_dir_all(store).expect("store dir");
    std::fs::write(
        store.join("agent_settings.json"),
        json!({
            "orchestrator_llm_provider": "llm_gem",
            "worker_llm_provider": "config:llm:cfg_gw",
            "wiki_chat_llm_provider": null,
            "agents": {
                "daily_root": { "provider_ref": "llm_gem" },
                "agent_search": { "provider_ref": "llm_missing" }
            }
        })
        .to_string(),
    )
    .expect("agent settings");
}

pub(super) fn config_instances() -> BTreeMap<String, LlmInstanceConfig> {
    let gateway: LlmInstanceConfig = serde_json::from_value(json!({
        "adapter": "llm_gateway",
        "gateway_binding": "pool:openai_codex",
        "model": "gpt-6-luna",
    }))
    .expect("gateway instance");
    let plain: LlmInstanceConfig = serde_json::from_value(json!({
        "adapter": "openai",
        "base_url": "https://api.openai.com/v1",
        "model": "model-name",
    }))
    .expect("plain instance");
    BTreeMap::from([("cfg_gw".to_owned(), gateway), ("plain".to_owned(), plain)])
}
