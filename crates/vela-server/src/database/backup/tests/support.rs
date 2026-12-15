//! Fixtures other test modules share: a migrated database file, and a JSON export and import of
//! it.

use super::super::*;
use crate::{
    config::DatabaseConfig,
    database::{Database, credentials::CredentialCipher},
};

pub(crate) fn cleanup_db_file(path: &std::path::Path) {
    for suffix in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
    }
}

pub(crate) async fn open_temp_db(label: &str) -> (Database, std::path::PathBuf) {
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

pub(crate) async fn export_json(db: &Database) -> Vec<u8> {
    db.export_backup(ExportBackupRequest {
        format: BackupFormat::Json,
        scope: BackupScope::Full,
        companion_settings: BackupCompanionSettings::default(),
    })
    .await
    .expect("export")
    .bytes
}

pub(crate) async fn import(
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

pub(crate) async fn model_rows(db: &Database) -> Vec<String> {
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
