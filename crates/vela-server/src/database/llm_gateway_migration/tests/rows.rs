//! Model rows: tags, duplicates, dropped `base_url`, timeouts, and account pins.

use std::collections::BTreeMap;

use serde_json::json;

use super::super::{StoredPins, migrate};
use super::fixtures::*;
use crate::services::llm_gateway::GatewayPin;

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

    let pins = StoredPins::new(pool.clone(), temp.path().to_path_buf(), None);
    let listed = crate::services::llm_gateway::GatewayPinSource::pins(&pins).await;
    assert_eq!(
        listed,
        vec![GatewayPin {
            account_key: "gw_codex_one".to_owned(),
            provider_key: "gateway:cx/gpt-7-pin@gw_codex_one".to_owned(),
            display_name: "Pinned GPT".to_owned(),
        }]
    );

    // A legacy row that binds the account and is still enabled is listed under its own key.
    seed_provider(pool, 51, "llm_live", "Live row", "llm_gateway", r#"{"gateway_binding":"account:gw_codex_one","model":"gpt-8","tags":["chat"]}"#).await;
    let listed = crate::services::llm_gateway::GatewayPinSource::pins(&pins).await;
    assert!(listed.contains(&GatewayPin {
        account_key: "gw_codex_one".to_owned(),
        provider_key: "llm_live".to_owned(),
        display_name: "Live row".to_owned(),
    }));
}
