//! Idempotency (G4), a run left partway, and bad-row handling of the migration.

use serde_json::json;

use super::super::migrate;
use super::fixtures::*;

#[tokio::test]
async fn g4_migration_is_idempotent() {
    let database = database().await;
    let pool = database.pool();
    let temp = tempfile::tempdir().expect("temp dir");
    seed_legacy(pool, temp.path()).await;
    let first = migrate(pool, &sources(temp.path(), None))
        .await
        .expect("first run");
    let after_first = snapshot(pool, temp.path()).await;

    let second = migrate(pool, &sources(temp.path(), None))
        .await
        .expect("second run");

    assert_eq!(first.models_created, 2);
    assert_eq!(second.models_created, 0);
    assert_eq!(second.changes, 0);
    assert_eq!(snapshot(pool, temp.path()).await, after_first);
}

#[tokio::test]
async fn g4_bad_row_is_kept_and_logged() {
    let database = database().await;
    let pool = database.pool();
    let temp = tempfile::tempdir().expect("temp dir");
    seed_provider(
        pool,
        40,
        "llm_bad",
        "Broken",
        "llm_gateway",
        r#"{"gateway_binding":"pool:nope","model":"x"}"#,
    )
    .await;
    seed_provider(
        pool,
        16,
        "llm_gem",
        "Gemini 3.8 Flash",
        "llm_gateway",
        GEMINI,
    )
    .await;
    sqlx::query("UPDATE background_settings SET orchestrator_llm_provider = 'llm_bad', worker_llm_provider = 'llm_gem' WHERE singleton = 1")
        .execute(pool)
        .await
        .expect("background settings");

    let report = migrate(pool, &sources(temp.path(), None))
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

/// G4 from a partial state: a store file the first run cannot update keeps the legacy rows, so the
/// ref it names can still be moved. The next run moves it and only then deletes the rows.
#[tokio::test]
async fn g4_a_store_file_that_cannot_be_updated_keeps_the_rows_for_the_next_run() {
    let database = database().await;
    let pool = database.pool();
    let temp = tempfile::tempdir().expect("temp dir");
    seed_provider(
        pool,
        16,
        "llm_gem",
        "Gemini 3.8 Flash",
        "llm_gateway",
        GEMINI,
    )
    .await;
    let settings = temp.path().join("agent_settings.json");
    std::fs::write(&settings, "{ not json").expect("unreadable agent settings");

    let first = migrate(pool, &sources(temp.path(), None))
        .await
        .expect("first run");

    assert!(first.retire_deferred);
    assert_eq!(provider_count(pool, "llm_gem").await, 1);

    std::fs::write(
        &settings,
        json!({ "worker_llm_provider": "llm_gem" }).to_string(),
    )
    .expect("readable agent settings");
    let second = migrate(pool, &sources(temp.path(), None))
        .await
        .expect("second run");

    assert!(!second.retire_deferred);
    assert_eq!(second.models_created, 0);
    let moved: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&settings).expect("agent settings"))
            .expect("agent settings json");
    assert_eq!(
        moved["worker_llm_provider"],
        "gateway:gm/gemini-3.8-flash-tiered"
    );
    assert_eq!(provider_count(pool, "llm_gem").await, 0);

    let third = migrate(pool, &sources(temp.path(), None))
        .await
        .expect("third run");
    assert_eq!(third.changes, 0);
}
