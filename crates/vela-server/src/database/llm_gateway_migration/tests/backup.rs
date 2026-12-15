//! A backup that still holds legacy gateway rows: after the import, the migration makes its model
//! rows and deletes the retired provider rows.

use super::super::{MigrationSources, migrate};
use super::fixtures::provider_count;
use crate::database::backup::{
    ImportMode,
    llm_gateway_models_tests::{cleanup_db_file, export_json, import, model_rows, open_temp_db},
};

#[tokio::test]
async fn old_backup_with_legacy_gateway_rows_gets_model_rows_and_the_retired_row_is_deleted() {
    let (src, src_path) = open_temp_db("legacy-src").await;
    let (dst, dst_path) = open_temp_db("legacy-dst").await;
    let store = tempfile::tempdir().expect("store dir");
    sqlx::query(
        "INSERT INTO providers (key, name, type, adapter, config_json, enabled, revision, created_at, updated_at) \
         VALUES ('llm_old', 'Old GPT', 'llm', 'llm_gateway', \
         '{\"gateway_binding\":\"pool:openai_codex\",\"model\":\"gpt-6-luna\",\"tags\":[\"chat\"]}', 1, 1, 1, 1)",
    )
    .execute(src.pool())
    .await
    .expect("legacy row");
    let payload = export_json(&src).await;

    import(&dst, &payload, ImportMode::Merge)
        .await
        .expect("import");
    assert!(model_rows(&dst).await.is_empty());
    migrate(
        dst.pool(),
        &MigrationSources {
            store_dir: store.path(),
            news_db: None,
        },
    )
    .await
    .expect("migration after import");

    let rows = model_rows(&dst).await;
    assert_eq!(rows.len(), 1);
    assert!(
        rows[0].starts_with("'cx/gpt-6-luna'|'openai_codex'|'gpt-6-luna'|'Old GPT'|1|'[\"chat\"]'")
    );
    assert_eq!(provider_count(dst.pool(), "llm_old").await, 0);
    cleanup_db_file(&src_path);
    cleanup_db_file(&dst_path);
}
