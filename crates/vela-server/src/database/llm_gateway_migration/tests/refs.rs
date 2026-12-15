//! Every stored place that names a legacy ref is rewritten to the `gateway:` ref.

use std::collections::BTreeMap;

use serde_json::Value;

use super::super::migrate;
use super::fixtures::*;
use crate::{
    config::OrchestratorSectionConfig,
    providers::config_catalog::ProviderRef,
    services::{
        inference_api::InferenceApi,
        llm_gateway::{GatewayModels, ModelRef},
        task_flow::gateway_model_entries,
    },
};
use tokio_util::sync::CancellationToken;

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
    let catalog = gateway_model_entries(&database, &OrchestratorSectionConfig::default()).await;
    assert!(catalog.iter().any(|entry| entry.provider_ref == gem));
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
    let catalog = gateway_model_entries(&database, &OrchestratorSectionConfig::default()).await;
    assert!(catalog.iter().any(|entry| entry.provider_ref == worker));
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
    let api = InferenceApi::new(Some(database.clone()), CancellationToken::new());
    let resolved = api.resolve("gpt6").await.expect("the alias still resolves");
    assert_eq!(resolved.model_id, "cx/gpt-6-luna");
    let model = GatewayModels::new(Some(pool.clone()))
        .get(&ModelRef::parse("cx/gpt-6-luna").expect("ref"))
        .await
        .expect("model lookup");
    assert!(model.is_some_and(|model| model.settings.enabled));
}
