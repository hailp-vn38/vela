//! Import of the `llm_gateway_models` rows of a backup: a merge upserts them by model ref, and a
//! replace import also drops the rows the backup does not hold.

use std::collections::HashSet;

use sqlx::{Row, Sqlite, Transaction};

use super::super::*;

pub(super) async fn upsert_gateway_models(
    tx: &mut Transaction<'_, Sqlite>,
    bundle: &DatabaseBackupBundle,
) -> Result<(), BackupError> {
    for model in &bundle.llm_gateway_models {
        sqlx::query(
            "INSERT INTO llm_gateway_models
             (model_ref, vendor, model, display_name, enabled, tags_json, context_limit_tokens,
              max_tokens, reasoning_effort, temperature_percent, timeout_profile, first_byte_ms,
              idle_ms, max_total_ms, options_json, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(model_ref) DO UPDATE SET
                 vendor = excluded.vendor,
                 model = excluded.model,
                 display_name = excluded.display_name,
                 enabled = excluded.enabled,
                 tags_json = excluded.tags_json,
                 context_limit_tokens = excluded.context_limit_tokens,
                 max_tokens = excluded.max_tokens,
                 reasoning_effort = excluded.reasoning_effort,
                 temperature_percent = excluded.temperature_percent,
                 timeout_profile = excluded.timeout_profile,
                 first_byte_ms = excluded.first_byte_ms,
                 idle_ms = excluded.idle_ms,
                 max_total_ms = excluded.max_total_ms,
                 options_json = excluded.options_json,
                 updated_at = excluded.updated_at",
        )
        .bind(&model.model_ref)
        .bind(&model.vendor)
        .bind(&model.model)
        .bind(&model.display_name)
        .bind(model.enabled)
        .bind(&model.tags_json)
        .bind(model.context_limit_tokens)
        .bind(model.max_tokens)
        .bind(&model.reasoning_effort)
        .bind(model.temperature_percent)
        .bind(&model.timeout_profile)
        .bind(model.first_byte_ms)
        .bind(model.idle_ms)
        .bind(model.max_total_ms)
        .bind(&model.options_json)
        .bind(model.created_at)
        .bind(model.updated_at)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

pub(super) async fn prune_gateway_models(
    tx: &mut Transaction<'_, Sqlite>,
    bundle: &DatabaseBackupBundle,
) -> Result<(), BackupError> {
    let keep_models: HashSet<&str> = bundle
        .llm_gateway_models
        .iter()
        .map(|m| m.model_ref.as_str())
        .collect();
    let existing_models = sqlx::query("SELECT id, model_ref FROM llm_gateway_models")
        .fetch_all(&mut **tx)
        .await?;
    for row in existing_models {
        let id: i64 = row.get("id");
        let key: String = row.get("model_ref");
        if !keep_models.contains(key.as_str()) {
            sqlx::query("DELETE FROM llm_gateway_models WHERE id = ?")
                .bind(id)
                .execute(&mut **tx)
                .await?;
        }
    }
    Ok(())
}
