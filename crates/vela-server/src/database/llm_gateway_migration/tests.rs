use std::{collections::BTreeMap, path::Path};

use serde_json::{Value, json};
use sqlx::SqlitePool;

use super::{MigrationSources, migrate};
use crate::{
    config::{DatabaseConfig, LlmInstanceConfig},
    database::Database,
    providers::config_catalog::ProviderRef,
    services::llm_gateway::{GatewayModels, ModelRef},
};

const GEMINI: &str = r#"{"gateway_binding":"pool:gemini","model":"gemini-3.8-flash-tiered","timeout_ms":60000,"max_tokens":65000,"context_limit_tokens":1000000,"reasoning_effort":"medium","temperature_percent":70,"tags":["chat","reasoning","vision"]}"#;
const COPILOT: &str = r#"{"gateway_binding":"pool:github_copilot","model":"gpt-4o-mini","timeout_ms":60000,"max_tokens":8000,"context_limit_tokens":200000,"tags":["chat"]}"#;
const MUSE_ALL: &str = r#"{"gateway_binding":"pool:muse","model":"muse-all","timeout_ms":300000,"max_tokens":120000,"tags":["chat","vision","image","video"]}"#;
const MUSE_ALL_DUPLICATE: &str = r#"{"gateway_binding":"pool:muse","model":"muse-all","timeout_ms":300000,"account_concurrency":4,"reasoning_effort":"high","cdp_port":1025,"headless":true}"#;

async fn database() -> Database {
    Database::connect(&DatabaseConfig {
        url: "sqlite::memory:".into(),
        max_connections: 1,
        ..Default::default()
    })
    .await
    .expect("database with migrations")
}

async fn seed_provider(pool: &SqlitePool, id: i64, key: &str, name: &str, adapter: &str, config: &str) {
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

async fn seed_account(pool: &SqlitePool, account_key: &str, vendor: &str) {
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

fn sources<'a>(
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

async fn model_row(pool: &SqlitePool, model_ref: &str) -> Option<(String, i64, String)> {
    sqlx::query_as(
        "SELECT display_name, enabled, tags_json FROM llm_gateway_models WHERE model_ref = ?",
    )
    .bind(model_ref)
    .fetch_optional(pool)
    .await
    .expect("model query")
}

async fn provider_enabled(pool: &SqlitePool, key: &str) -> i64 {
    sqlx::query_scalar("SELECT enabled FROM providers WHERE key = ?")
        .bind(key)
        .fetch_one(pool)
        .await
        .expect("provider enabled")
}

/// Every stored text that the migration may change, as one comparable list.
async fn snapshot(pool: &SqlitePool, store: &Path) -> Vec<String> {
    let mut lines = Vec::new();
    for sql in [
        "SELECT quote(model_ref)||'|'||quote(display_name)||'|'||quote(enabled)||'|'||quote(tags_json)||'|'||quote(max_total_ms) FROM llm_gateway_models ORDER BY model_ref",
        "SELECT quote(key)||'|'||quote(enabled) FROM providers ORDER BY key",
        "SELECT quote(orchestrator_llm_provider)||'|'||quote(worker_llm_provider) FROM background_settings",
        "SELECT quote(analysis_provider_ref) FROM knowledge_processing_settings",
        "SELECT quote(provider_source)||'|'||quote(provider_id)||'|'||quote(config_provider_key) FROM template_provider_bindings ORDER BY id",
        "SELECT quote(alias)||'|'||quote(provider_id)||'|'||quote(model_ref) FROM inference_api_aliases ORDER BY alias",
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
async fn seed_legacy(pool: &SqlitePool, store: &Path) {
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

fn config_instances() -> BTreeMap<String, LlmInstanceConfig> {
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

#[tokio::test]
async fn g4_migration_is_idempotent() {
    let database = database().await;
    let pool = database.pool();
    let temp = tempfile::tempdir().expect("temp dir");
    seed_legacy(pool, temp.path()).await;
    let instances = config_instances();
    let first = migrate(pool, &sources(temp.path(), None, &instances))
        .await
        .expect("first run");
    let after_first = snapshot(pool, temp.path()).await;

    let second = migrate(pool, &sources(temp.path(), None, &instances))
        .await
        .expect("second run");

    assert_eq!(first.models_created, 4);
    assert_eq!(second.models_created, 0);
    assert_eq!(second.changes, 0);
    assert_eq!(snapshot(pool, temp.path()).await, after_first);
}

#[tokio::test]
async fn g4_bad_row_is_kept_and_logged() {
    let database = database().await;
    let pool = database.pool();
    let temp = tempfile::tempdir().expect("temp dir");
    seed_provider(pool, 40, "llm_bad", "Broken", "llm_gateway", r#"{"gateway_binding":"pool:nope","model":"x"}"#).await;
    seed_provider(pool, 16, "llm_gem", "Gemini 3.8 Flash", "llm_gateway", GEMINI).await;
    sqlx::query("UPDATE background_settings SET orchestrator_llm_provider = 'llm_bad', worker_llm_provider = 'llm_gem' WHERE singleton = 1")
        .execute(pool)
        .await
        .expect("background settings");
    let instances = BTreeMap::new();

    let report = migrate(pool, &sources(temp.path(), None, &instances))
        .await
        .expect("run");

    assert_eq!(report.skipped.len(), 1);
    assert_eq!(report.skipped[0].key, "llm_bad");
    assert_eq!(report.models_created, 1);
    assert_eq!(provider_enabled(pool, "llm_bad").await, 1);
    let (orchestrator, worker): (String, String) =
        sqlx::query_as("SELECT orchestrator_llm_provider, worker_llm_provider FROM background_settings WHERE singleton = 1")
            .fetch_one(pool)
            .await
            .expect("background settings");
    assert_eq!(orchestrator, "llm_bad");
    assert_eq!(worker, "gateway:gm/gemini-3.8-flash-tiered");
}

#[tokio::test]
async fn old_ref_is_rewritten_in_every_stored_place() {
    let database = database().await;
    let pool = database.pool();
    let temp = tempfile::tempdir().expect("temp dir");
    seed_legacy(pool, temp.path()).await;
    let news = temp.path().join("news.sqlite");
    let news_pool = sqlx::SqlitePool::connect(&format!("sqlite://{}?mode=rwc", news.display()))
        .await
        .expect("news db");
    sqlx::query("CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL)")
        .execute(&news_pool)
        .await
        .expect("news table");
    sqlx::query("INSERT INTO settings (key, value) VALUES ('llm_provider', 'llm_gem')")
        .execute(&news_pool)
        .await
        .expect("news setting");
    news_pool.close().await;
    let instances = config_instances();

    migrate(pool, &sources(temp.path(), Some(&news), &instances))
        .await
        .expect("run");

    let gem = "gateway:gm/gemini-3.8-flash-tiered";
    let (orchestrator, worker): (String, String) =
        sqlx::query_as("SELECT orchestrator_llm_provider, worker_llm_provider FROM background_settings WHERE singleton = 1")
            .fetch_one(pool)
            .await
            .expect("background");
    assert_eq!(orchestrator, gem);
    assert_eq!(worker, "gateway:cx/gpt-6-luna");
    let analysis: String = sqlx::query_scalar("SELECT analysis_provider_ref FROM knowledge_processing_settings WHERE singleton = 1")
        .fetch_one(pool)
        .await
        .expect("knowledge");
    assert_eq!(analysis, gem);
    let binding: (String, Option<i64>, Option<String>) = sqlx::query_as(
        "SELECT provider_source, provider_id, config_provider_key FROM template_provider_bindings WHERE template_id = 1",
    )
    .fetch_one(pool)
    .await
    .expect("binding");
    assert_eq!(binding, ("gateway".to_owned(), None, Some("gm/gemini-3.8-flash-tiered".to_owned())));
    let alias: Option<String> = sqlx::query_scalar("SELECT model_ref FROM inference_api_aliases WHERE alias = 'new'")
        .fetch_one(pool)
        .await
        .expect("alias");
    assert_eq!(alias.as_deref(), Some("gm/gemini-3.8-flash-tiered"));
    let usage: (String, Option<i64>, String) = sqlx::query_as(
        "SELECT provider_key, provider_id, model FROM llm_usage_hourly WHERE model = 'gemini-3.8-flash-tiered'",
    )
    .fetch_one(pool)
    .await
    .expect("llm usage");
    assert_eq!(usage, (gem.to_owned(), None, "gemini-3.8-flash-tiered".to_owned()));

    let file: Value = serde_json::from_str(
        &std::fs::read_to_string(temp.path().join("agent_settings.json")).expect("settings file"),
    )
    .expect("settings json");
    assert_eq!(file["orchestrator_llm_provider"], gem);
    assert_eq!(file["worker_llm_provider"], "gateway:cx/gpt-6-luna");
    assert_eq!(file["agents"]["daily_root"]["provider_ref"], gem);
    assert_eq!(file["agents"]["agent_search"]["provider_ref"], "llm_missing");
    let news_value: String = sqlx::query_scalar("SELECT value FROM settings WHERE key = 'llm_provider'")
        .fetch_one(&sqlx::SqlitePool::connect(&format!("sqlite://{}?mode=ro", news.display())).await.expect("news read"))
        .await
        .expect("news value");
    assert_eq!(news_value, gem);
    assert_eq!(provider_enabled(pool, "llm_gem").await, 0);
    assert_eq!(provider_enabled(pool, "llm_plain").await, 1);
}

#[tokio::test]
async fn config_gateway_instance_ref_is_rewritten_and_plain_instance_is_not() {
    let database = database().await;
    let pool = database.pool();
    let temp = tempfile::tempdir().expect("temp dir");
    sqlx::query("UPDATE background_settings SET orchestrator_llm_provider = 'config:llm:plain', worker_llm_provider = 'config:llm:cfg_gw' WHERE singleton = 1")
        .execute(pool)
        .await
        .expect("background settings");
    let instances = config_instances();

    let report = migrate(pool, &sources(temp.path(), None, &instances))
        .await
        .expect("run");

    assert_eq!(report.models_created, 1);
    let (orchestrator, worker): (String, String) =
        sqlx::query_as("SELECT orchestrator_llm_provider, worker_llm_provider FROM background_settings WHERE singleton = 1")
            .fetch_one(pool)
            .await
            .expect("background");
    assert_eq!(orchestrator, "config:llm:plain");
    assert_eq!(worker, "gateway:cx/gpt-6-luna");
    assert_eq!(
        model_row(pool, "cx/gpt-6-luna").await,
        Some(("cfg_gw".to_owned(), 1, r#"["chat"]"#.to_owned()))
    );
    assert!(ProviderRef::parse(&worker, Some("llm")).is_ok());
}

#[tokio::test]
async fn alias_keeps_its_model_and_usage_follows_the_canonical_ref() {
    let database = database().await;
    let pool = database.pool();
    let temp = tempfile::tempdir().expect("temp dir");
    seed_provider(pool, 19, "llm_gpt6", "GPT-6 Luna", "llm_gateway", r#"{"gateway_binding":"pool:openai_codex","model":"gpt-6-luna","tags":["chat"]}"#).await;
    sqlx::query("INSERT INTO inference_api_keys (id, name, key_prefix, key_hash, enabled, revision, created_at, updated_at) VALUES (1, 'k', 'p', 'h', 1, 1, 1, 1)")
        .execute(pool)
        .await
        .expect("api key");
    sqlx::query("INSERT INTO inference_api_aliases (alias, provider_id, created_at) VALUES ('gpt6', 19, 1)")
        .execute(pool)
        .await
        .expect("alias");
    sqlx::query("INSERT INTO inference_api_usage_hourly (api_key_id, model_id, hour_start, requests) VALUES (1, 'openai_codex/gpt-6-luna', 100, 2), (1, 'cx/gpt-6-luna', 100, 3)")
        .execute(pool)
        .await
        .expect("usage");
    sqlx::query("INSERT INTO llm_usage_hourly (provider_key, provider_id, model, source, hour_start, requests) VALUES ('llm_gpt6', 19, 'gpt-6-luna', 'agent', 100, 1)")
        .execute(pool)
        .await
        .expect("llm usage");
    let instances = BTreeMap::new();

    migrate(pool, &sources(temp.path(), None, &instances))
        .await
        .expect("run");

    let alias: Option<String> = sqlx::query_scalar("SELECT model_ref FROM inference_api_aliases WHERE alias = 'gpt6'")
        .fetch_one(pool)
        .await
        .expect("alias");
    assert_eq!(alias.as_deref(), Some("cx/gpt-6-luna"));
    let usage: Vec<(String, i64)> = sqlx::query_as("SELECT model_id, requests FROM inference_api_usage_hourly ORDER BY model_id")
        .fetch_all(pool)
        .await
        .expect("usage");
    assert_eq!(usage, vec![("cx/gpt-6-luna".to_owned(), 5)]);
    let llm: (String, Option<i64>, i64) = sqlx::query_as("SELECT provider_key, provider_id, requests FROM llm_usage_hourly")
        .fetch_one(pool)
        .await
        .expect("llm usage");
    assert_eq!(llm, ("gateway:cx/gpt-6-luna".to_owned(), None, 1));
    let model = GatewayModels::new(Some(pool.clone()))
        .get(&ModelRef::parse("cx/gpt-6-luna").expect("ref"))
        .await
        .expect("model lookup");
    assert!(model.is_some_and(|model| model.settings.enabled));
}

#[tokio::test]
async fn muse_row_without_tags_gets_the_muse_defaults() {
    let database = database().await;
    let pool = database.pool();
    let temp = tempfile::tempdir().expect("temp dir");
    seed_provider(pool, 30, "llm_mu3", "Muse Chat", "llm_gateway", r#"{"gateway_binding":"pool:muse","model":"muse-chat"}"#).await;
    let instances = BTreeMap::new();

    migrate(pool, &sources(temp.path(), None, &instances))
        .await
        .expect("run");

    assert_eq!(
        model_row(pool, "mu/muse-chat").await,
        Some(("Muse Chat".to_owned(), 1, r#"["chat","vision","image","video"]"#.to_owned()))
    );
}

#[tokio::test]
async fn duplicate_model_refs_keep_the_lowest_id_and_both_refs_move() {
    let database = database().await;
    let pool = database.pool();
    let temp = tempfile::tempdir().expect("temp dir");
    seed_legacy(pool, temp.path()).await;
    let instances = BTreeMap::new();

    let report = migrate(pool, &sources(temp.path(), None, &instances))
        .await
        .expect("run");

    assert_eq!(report.duplicates, vec!["llm_mu2".to_owned()]);
    assert_eq!(
        model_row(pool, "mu/muse-all").await.map(|row| row.0),
        Some("Muse All".to_owned())
    );
    assert_eq!(report.ref_map["llm_mu2"], "gateway:mu/muse-all");
    assert_eq!(report.ref_map["llm_mu1"], "gateway:mu/muse-all");
}

#[tokio::test]
async fn base_url_is_dropped_and_a_long_legacy_timeout_stays_as_max_total() {
    let database = database().await;
    let pool = database.pool();
    let temp = tempfile::tempdir().expect("temp dir");
    seed_provider(pool, 60, "llm_long", "Long", "llm_gateway", r#"{"gateway_binding":"pool:gemini","model":"gemini-long","base_url":"https://x.example/v1","timeout_ms":900000}"#).await;
    seed_provider(pool, 61, "llm_short", "Short", "llm_gateway", r#"{"gateway_binding":"pool:gemini","model":"gemini-short","timeout_ms":60000}"#).await;
    let instances = BTreeMap::new();

    let report = migrate(pool, &sources(temp.path(), None, &instances))
        .await
        .expect("run");

    assert_eq!(report.base_url_dropped, vec!["llm_long".to_owned()]);
    let max_total = |model: &'static str| {
        let pool = pool.clone();
        async move {
            sqlx::query_scalar::<_, Option<i64>>("SELECT max_total_ms FROM llm_gateway_models WHERE model_ref = ?")
                .bind(model)
                .fetch_one(&pool)
                .await
                .expect("max total")
        }
    };
    assert_eq!(max_total("gm/gemini-long").await, Some(900_000));
    assert_eq!(max_total("gm/gemini-short").await, None);
}

#[tokio::test]
async fn account_bound_row_pins_its_ref_and_the_pin_source_lists_it() {
    let database = database().await;
    let pool = database.pool();
    let temp = tempfile::tempdir().expect("temp dir");
    seed_account(pool, "gw_codex_one", "openai_codex").await;
    seed_provider(pool, 50, "llm_acc", "Pinned GPT", "llm_gateway", r#"{"gateway_binding":"account:gw_codex_one","model":"gpt-7-pin","tags":["chat"]}"#).await;
    sqlx::query("UPDATE background_settings SET orchestrator_llm_provider = 'llm_acc' WHERE singleton = 1")
        .execute(pool)
        .await
        .expect("background");
    std::fs::write(
        temp.path().join("agent_settings.json"),
        json!({ "worker_llm_provider": "gateway:cx/gpt-6-luna" }).to_string(),
    )
    .expect("agent settings");
    let instances = BTreeMap::new();

    migrate(pool, &sources(temp.path(), None, &instances))
        .await
        .expect("run");

    let orchestrator: String = sqlx::query_scalar("SELECT orchestrator_llm_provider FROM background_settings WHERE singleton = 1")
        .fetch_one(pool)
        .await
        .expect("background");
    assert_eq!(orchestrator, "gateway:cx/gpt-7-pin@gw_codex_one");
    assert!(model_row(pool, "cx/gpt-7-pin").await.is_some());

    let pins = super::StoredPins::new(pool.clone(), temp.path().to_path_buf(), None);
    let listed = crate::services::llm_gateway::GatewayPinSource::pinned_models(&pins).await;
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].model_ref.to_string(), "cx/gpt-7-pin@gw_codex_one");
    assert_eq!(listed[0].display_name, "Pinned GPT");
}
