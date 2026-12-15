//! Idempotency (G4) and bad-row handling of the migration.

use std::collections::BTreeMap;

use super::super::migrate;
use super::fixtures::*;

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
