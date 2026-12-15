//! Provider refs stored outside the server database: `agent_settings.json` in the orchestrator
//! store, the `agent_runs` history of `orchestrator.db`, and the news database. Each file is
//! optional: a missing one has nothing to move. A file that exists but cannot be read, parsed or
//! written is logged and reported as `None`, so the run keeps the legacy rows for the next run.

use std::{collections::BTreeMap, path::Path};

use serde_json::Value;
use sqlx::{ConnectOptions, Connection, SqliteConnection, sqlite::SqliteConnectOptions};

pub(super) const AGENT_SETTINGS_FILE_NAME: &str = "agent_settings.json";
const ORCHESTRATOR_DB_FILE: &str = "orchestrator.db";

/// Replaces every string value that equals a legacy ref. Returns how many values changed. Only
/// whole values match, so text that merely contains a ref is left alone.
pub(crate) fn rewrite_refs_in_json(value: &mut Value, ref_map: &BTreeMap<String, String>) -> usize {
    match value {
        Value::String(text) => match ref_map.get(text.as_str()) {
            Some(replacement) => {
                *text = replacement.clone();
                1
            }
            None => 0,
        },
        Value::Array(items) => items
            .iter_mut()
            .map(|item| rewrite_refs_in_json(item, ref_map))
            .sum(),
        Value::Object(fields) => fields
            .values_mut()
            .map(|field| rewrite_refs_in_json(field, ref_map))
            .sum(),
        _ => 0,
    }
}

pub(super) fn rewrite_agent_settings(
    store_dir: &Path,
    ref_map: &BTreeMap<String, String>,
) -> Option<usize> {
    let path = store_dir.join(AGENT_SETTINGS_FILE_NAME);
    let raw = match std::fs::read_to_string(&path) {
        Ok(raw) => raw,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Some(0),
        Err(error) => {
            tracing::warn!(error = %error, "llm gateway migration could not read agent settings");
            return None;
        }
    };
    let mut value: Value = match serde_json::from_str(&raw) {
        Ok(value) => value,
        Err(error) => {
            tracing::warn!(error = %error, "llm gateway migration could not parse agent settings");
            return None;
        }
    };
    let changed = rewrite_refs_in_json(&mut value, ref_map);
    let left = count_llm_refs(&value);
    if left > 0 {
        tracing::warn!(
            refs = left,
            "llm gateway migration left agent settings refs that name no migrated provider"
        );
    }
    if changed == 0 {
        return Some(0);
    }
    let body = match serde_json::to_string_pretty(&value) {
        Ok(body) => body,
        Err(error) => {
            tracing::warn!(error = %error, "llm gateway migration could not encode agent settings");
            return None;
        }
    };
    if let Err(error) = std::fs::write(&path, body) {
        tracing::warn!(error = %error, "llm gateway migration could not write agent settings");
        return None;
    }
    Some(changed)
}

/// Strings that still name a legacy `llm_<key>` provider row.
fn count_llm_refs(value: &Value) -> usize {
    match value {
        Value::String(text) => usize::from(text.starts_with("llm_")),
        Value::Array(items) => items.iter().map(count_llm_refs).sum(),
        Value::Object(fields) => fields.values().map(count_llm_refs).sum(),
        _ => 0,
    }
}

pub(super) async fn rewrite_orchestrator_runs(
    store_dir: &Path,
    ref_map: &BTreeMap<String, String>,
) -> Option<usize> {
    let path = store_dir.join(ORCHESTRATOR_DB_FILE);
    if !path.is_file() {
        return Some(0);
    }
    let mut connection = open_existing(&path).await?;
    let mut changes = 0;
    for (legacy, provider_ref) in ref_map {
        let result = sqlx::query("UPDATE agent_runs SET provider_id = ? WHERE provider_id = ?")
            .bind(provider_ref)
            .bind(legacy)
            .execute(&mut connection)
            .await;
        match result {
            Ok(done) => changes += done.rows_affected() as usize,
            Err(error) => {
                tracing::warn!(error = %error, "llm gateway migration could not update run history");
                let _ = connection.close().await;
                return None;
            }
        }
    }
    let _ = connection.close().await;
    Some(changes)
}

pub(super) async fn rewrite_news_settings(
    news_db: Option<&Path>,
    ref_map: &BTreeMap<String, String>,
) -> Option<usize> {
    let Some(path) = news_db.filter(|path| path.is_file()) else {
        return Some(0);
    };
    let mut connection = open_existing(path).await?;
    let mut changes = 0;
    for (legacy, provider_ref) in ref_map {
        let result =
            sqlx::query("UPDATE settings SET value = ? WHERE key = 'llm_provider' AND value = ?")
                .bind(provider_ref)
                .bind(legacy)
                .execute(&mut connection)
                .await;
        match result {
            Ok(done) => changes += done.rows_affected() as usize,
            Err(error) => {
                tracing::warn!(error = %error, "llm gateway migration could not update news settings");
                let _ = connection.close().await;
                return None;
            }
        }
    }
    let _ = connection.close().await;
    Some(changes)
}

/// Opens an existing SQLite file without creating it.
async fn open_existing(path: &Path) -> Option<SqliteConnection> {
    let options = SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(false);
    match options.connect().await {
        Ok(connection) => Some(connection),
        Err(error) => {
            tracing::warn!(error = %error, "llm gateway migration could not open a store file");
            None
        }
    }
}
