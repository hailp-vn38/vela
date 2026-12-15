//! The `llm_gateway_models` rows of a backup. They survive export and import unchanged, and a backup
//! that still holds legacy gateway rows gets its model rows from the migration after the import.

use super::*;
use crate::{
    config::DatabaseConfig,
    database::{Database, credentials::CredentialCipher, llm_gateway_migration},
    services::llm_gateway::{GatewayModelSettings, GatewayModels, ModelRef},
};
use std::collections::BTreeMap;

fn cleanup_db_file(path: &std::path::Path) {
    for suffix in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
    }
}

async fn open_temp_db(label: &str) -> (Database, std::path::PathBuf) {
    let path = std::env::temp_dir().join(format!(
        "vela-gateway-models-{label}-{}.db",
        uuid::Uuid::new_v4()
    ));
    let db = Database::connect(&DatabaseConfig {
        url: format!("sqlite://{}", path.display()),
        max_connections: 4,
        busy_timeout_ms: 5_000,
        migrate_on_start: true,
        devices: Default::default(),
        history: Default::default(),
    })
    .await
    .expect("connect test db");
    (db, path)
}

fn cipher() -> CredentialCipher {
    CredentialCipher::new(1, &[0x21; 32]).expect("cipher")
}

async fn export_json(db: &Database) -> Vec<u8> {
    db.export_backup(ExportBackupRequest {
        format: BackupFormat::Json,
        scope: BackupScope::Full,
        companion_settings: BackupCompanionSettings::default(),
    })
    .await
    .expect("export")
    .bytes
}

async fn import(
    db: &Database,
    payload: &[u8],
    mode: ImportMode,
) -> Result<BackupImportOutcome, BackupError> {
    let cipher = cipher();
    db.import_backup(ImportBackupRequest {
        request_id: "req-gateway-models",
        payload,
        options: BackupImportOptions {
            mode,
            scope: BackupScope::Full,
            clear_unreadable_credentials: true,
        },
        secret_resolver: &cipher,
    })
    .await
}

async fn model_rows(db: &Database) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT quote(model_ref)||'|'||quote(vendor)||'|'||quote(model)||'|'||quote(display_name)||'|'||\
         quote(enabled)||'|'||quote(tags_json)||'|'||quote(context_limit_tokens)||'|'||quote(max_tokens)||'|'||\
         quote(reasoning_effort)||'|'||quote(temperature_percent)||'|'||quote(timeout_profile)||'|'||\
         quote(first_byte_ms)||'|'||quote(idle_ms)||'|'||quote(max_total_ms)||'|'||quote(options_json)||'|'||\
         quote(created_at)||'|'||quote(updated_at) FROM llm_gateway_models ORDER BY model_ref"
    )
    .fetch_all(db.pool())
    .await
    .expect("model rows")
}

fn settings(model: &str, display: &str, tags: &[&str]) -> GatewayModelSettings {
    let mut settings = GatewayModelSettings::new(ModelRef::parse(model).expect("ref"), display.to_owned());
    settings.tags = tags.iter().map(|tag| (*tag).to_owned()).collect();
    settings
}

#[tokio::test]
async fn llm_gateway_models_survive_export_and_import_unchanged() {
    let (src, src_path) = open_temp_db("roundtrip-src").await;
    let (dst, dst_path) = open_temp_db("roundtrip-dst").await;
    let models = GatewayModels::new(Some(src.pool().clone()));
    let mut luna = settings("cx/gpt-6-luna", "GPT-6 Luna", &["chat", "reasoning", "vision"]);
    luna.max_tokens = Some(128_000);
    luna.context_limit_tokens = Some(1_050_000);
    luna.reasoning_effort = Some("high".to_owned());
    luna.timeout_profile = Some("agentic".to_owned());
    models.create(luna).await.expect("luna");
    let mut muse = settings("mu/muse-all", "Muse", &["chat", "vision", "image", "video"]);
    muse.options_json = Some(r#"{"account_concurrency":4}"#.to_owned());
    muse.enabled = false;
    models.create(muse).await.expect("muse");
    let before = model_rows(&src).await;

    let payload = export_json(&src).await;
    import(&dst, &payload, ImportMode::Merge).await.expect("import");

    assert_eq!(model_rows(&dst).await, before);
    assert_eq!(before.len(), 2);
    cleanup_db_file(&src_path);
    cleanup_db_file(&dst_path);
}

#[tokio::test]
async fn old_backup_with_legacy_gateway_rows_gets_model_rows_after_the_migration() {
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

    import(&dst, &payload, ImportMode::Merge).await.expect("import");
    assert!(model_rows(&dst).await.is_empty());
    llm_gateway_migration::migrate(
        dst.pool(),
        &llm_gateway_migration::MigrationSources {
            store_dir: store.path(),
            news_db: None,
            llm_instances: &BTreeMap::new(),
        },
    )
    .await
    .expect("migration after import");

    let rows = model_rows(&dst).await;
    assert_eq!(rows.len(), 1);
    assert!(rows[0].starts_with("'cx/gpt-6-luna'|'openai_codex'|'gpt-6-luna'|'Old GPT'|1|'[\"chat\"]'"));
    let enabled: i64 = sqlx::query_scalar("SELECT enabled FROM providers WHERE key = 'llm_old'")
        .fetch_one(dst.pool())
        .await
        .expect("provider");
    assert_eq!(enabled, 0);
    cleanup_db_file(&src_path);
    cleanup_db_file(&dst_path);
}

#[tokio::test]
async fn replace_import_drops_model_rows_the_backup_does_not_hold() {
    let (src, src_path) = open_temp_db("replace-src").await;
    let (dst, dst_path) = open_temp_db("replace-dst").await;
    GatewayModels::new(Some(src.pool().clone()))
        .create(settings("cx/gpt-6-luna", "GPT-6 Luna", &["chat"]))
        .await
        .expect("source model");
    GatewayModels::new(Some(dst.pool().clone()))
        .create(settings("gm/gemini-3.8-flash-tiered", "Gemini", &["chat"]))
        .await
        .expect("target model");
    let payload = export_json(&src).await;

    import(&dst, &payload, ImportMode::Replace).await.expect("replace import");

    assert_eq!(model_rows(&dst).await, model_rows(&src).await);
    cleanup_db_file(&src_path);
    cleanup_db_file(&dst_path);
}
