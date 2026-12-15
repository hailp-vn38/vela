//! The alias rebuild and the delete of the migrated legacy rows. The rebuild runs first, so the
//! delete cannot cascade into an alias, and both wait until every alias has its model ref.

use std::collections::BTreeMap;

use super::super::migrate;
use super::fixtures::*;

const GEMINI_REF: &str = "gm/gemini-3.8-flash-tiered";

async fn alias_model_ref(pool: &sqlx::SqlitePool, alias: &str) -> Option<String> {
    sqlx::query_scalar("SELECT model_ref FROM inference_api_aliases WHERE alias = ?")
        .bind(alias)
        .fetch_optional(pool)
        .await
        .expect("alias query")
        .flatten()
}

async fn column_names(pool: &sqlx::SqlitePool, table: &str) -> Vec<String> {
    sqlx::query_scalar(&format!("SELECT name FROM pragma_table_info('{table}')"))
        .fetch_all(pool)
        .await
        .expect("table info")
}

#[tokio::test]
async fn aliases_are_rebuilt_on_model_ref_and_the_migrated_rows_are_deleted() {
    let database = database().await;
    let pool = database.pool();
    let temp = tempfile::tempdir().expect("temp dir");
    seed_provider(pool, 7, "llm_gemini", "Gemini", "llm_gateway", GEMINI).await;
    sqlx::query(
        "INSERT INTO inference_api_aliases (alias, provider_id, created_at) VALUES ('new', 7, 1)",
    )
    .execute(pool)
    .await
    .expect("alias");
    let instances = BTreeMap::new();

    migrate(pool, &sources(temp.path(), None, &instances))
        .await
        .expect("run");

    assert_eq!(
        alias_model_ref(pool, "new").await.as_deref(),
        Some(GEMINI_REF)
    );
    let columns = column_names(pool, "inference_api_aliases").await;
    assert!(
        !columns.iter().any(|name| name == "provider_id"),
        "{columns:?}"
    );
    let model_ref_not_null: i64 = sqlx::query_scalar(
        "SELECT \"notnull\" FROM pragma_table_info('inference_api_aliases') WHERE name = 'model_ref'",
    )
    .fetch_one(pool)
    .await
    .expect("model_ref column");
    assert_eq!(model_ref_not_null, 1);
    assert_eq!(provider_count(pool, "llm_gemini").await, 0);
    assert!(model_row(pool, GEMINI_REF).await.is_some());
}

#[tokio::test]
async fn while_an_alias_is_unmapped_nothing_is_rebuilt_or_deleted() {
    let database = database().await;
    let pool = database.pool();
    let temp = tempfile::tempdir().expect("temp dir");
    seed_provider(pool, 7, "llm_gemini", "Gemini", "llm_gateway", GEMINI).await;
    seed_provider(
        pool,
        8,
        "llm_orphan",
        "Orphan",
        "llm_gateway",
        r#"{"gateway_binding":"account:missing","model":"gemini-orphan"}"#,
    )
    .await;
    for (alias, id) in [("new", 7), ("stale", 8)] {
        sqlx::query(
            "INSERT INTO inference_api_aliases (alias, provider_id, created_at) VALUES (?, ?, 1)",
        )
        .bind(alias)
        .bind(id)
        .execute(pool)
        .await
        .expect("alias");
    }
    let instances = BTreeMap::new();

    migrate(pool, &sources(temp.path(), None, &instances))
        .await
        .expect("run");

    assert_eq!(
        alias_model_ref(pool, "new").await.as_deref(),
        Some(GEMINI_REF)
    );
    assert_eq!(alias_model_ref(pool, "stale").await, None);
    assert!(
        column_names(pool, "inference_api_aliases")
            .await
            .contains(&"provider_id".to_owned())
    );
    assert_eq!(provider_count(pool, "llm_gemini").await, 1);
    assert_eq!(provider_count(pool, "llm_orphan").await, 1);
}

#[tokio::test]
async fn a_run_after_the_delete_changes_nothing_and_the_alias_still_resolves() {
    let database = database().await;
    let pool = database.pool();
    let temp = tempfile::tempdir().expect("temp dir");
    seed_provider(pool, 7, "llm_gemini", "Gemini", "llm_gateway", GEMINI).await;
    sqlx::query(
        "INSERT INTO inference_api_aliases (alias, provider_id, created_at) VALUES ('new', 7, 1)",
    )
    .execute(pool)
    .await
    .expect("alias");
    let instances = BTreeMap::new();
    migrate(pool, &sources(temp.path(), None, &instances))
        .await
        .expect("first run");

    let second = migrate(pool, &sources(temp.path(), None, &instances))
        .await
        .expect("second run");

    assert_eq!(second.changes, 0);
    assert_eq!(second.models_created, 0);
    assert_eq!(
        alias_model_ref(pool, "new").await.as_deref(),
        Some(GEMINI_REF)
    );
}

#[tokio::test]
async fn a_row_a_restricting_reference_still_names_is_kept_and_the_others_are_deleted() {
    let database = database().await;
    let pool = database.pool();
    let temp = tempfile::tempdir().expect("temp dir");
    seed_provider(pool, 7, "llm_gemini", "Gemini", "llm_gateway", GEMINI).await;
    seed_provider(pool, 8, "llm_copilot", "Copilot", "llm_gateway", COPILOT).await;
    sqlx::query("INSERT INTO agent_templates (id, key, name, language, prompt, enabled, revision, created_at, updated_at) VALUES (2, 'tpl2', 'Other', 'vi', 'prompt', 1, 1, 1, 1)")
        .execute(pool)
        .await
        .expect("template");
    // Only `llm` bindings are rewritten, so this ASR slot keeps its restricting reference.
    sqlx::query("INSERT INTO template_provider_bindings (template_id, provider_type, provider_source, provider_id, created_at, updated_at) VALUES (2, 'asr', 'database', 7, 1, 1)")
        .execute(pool)
        .await
        .expect("binding");
    let instances = BTreeMap::new();

    migrate(pool, &sources(temp.path(), None, &instances))
        .await
        .expect("the run finishes");

    assert_eq!(provider_count(pool, "llm_gemini").await, 1);
    assert_eq!(provider_count(pool, "llm_copilot").await, 0);
}

#[tokio::test]
async fn an_alias_can_be_set_after_the_rebuild_and_resolves() {
    let database = database().await;
    let pool = database.pool();
    let temp = tempfile::tempdir().expect("temp dir");
    seed_provider(pool, 7, "llm_gemini", "Gemini", "llm_gateway", GEMINI).await;
    let instances = BTreeMap::new();
    migrate(pool, &sources(temp.path(), None, &instances))
        .await
        .expect("run");
    let model_id: i64 = sqlx::query_scalar("SELECT id FROM llm_gateway_models WHERE model_ref = ?")
        .bind(GEMINI_REF)
        .fetch_one(pool)
        .await
        .expect("model id");

    database
        .set_inference_api_alias(GEMINI_REF, model_id, "gemini2", "req-rebuild")
        .await
        .expect("alias write");

    assert_eq!(
        alias_model_ref(pool, "gemini2").await.as_deref(),
        Some(GEMINI_REF)
    );
    let api = crate::services::inference_api::InferenceApi::new(
        Some(database.clone()),
        tokio_util::sync::CancellationToken::new(),
    );
    let resolved = api.resolve("gemini2").await.expect("the alias resolves");
    assert_eq!(resolved.model_id, GEMINI_REF);
}
