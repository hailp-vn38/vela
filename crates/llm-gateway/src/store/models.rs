//! Rows of `llm_gateway_models`.
use sqlx::{Sqlite, SqlitePool, query::Query, sqlite::SqliteArguments};

use crate::catalog::GatewayModelSettings;

#[derive(Debug, sqlx::FromRow)]
pub(crate) struct ModelRow {
    pub id: i64,
    pub model_ref: String,
    pub display_name: String,
    pub enabled: i64,
    pub tags_json: String,
    pub context_limit_tokens: Option<i64>,
    pub max_tokens: Option<i64>,
    pub reasoning_effort: Option<String>,
    pub temperature_percent: Option<i64>,
    pub timeout_profile: Option<String>,
    pub first_byte_ms: Option<i64>,
    pub idle_ms: Option<i64>,
    pub max_total_ms: Option<i64>,
    pub options_json: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

const COLUMNS: &str = "id, model_ref, display_name, enabled, tags_json, context_limit_tokens, \
    max_tokens, reasoning_effort, temperature_percent, timeout_profile, first_byte_ms, idle_ms, \
    max_total_ms, options_json, created_at, updated_at";

pub(crate) async fn list(pool: &SqlitePool) -> sqlx::Result<Vec<ModelRow>> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM llm_gateway_models ORDER BY id ASC"
    )))
    .fetch_all(pool)
    .await
}

/// The row for a `model_ref` key, which carries no `@account`.
pub(crate) async fn get_by_key(
    pool: &SqlitePool,
    model_key: &str,
) -> sqlx::Result<Option<ModelRow>> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM llm_gateway_models WHERE model_ref = ?"
    )))
    .bind(model_key)
    .fetch_optional(pool)
    .await
}

pub(crate) async fn get_by_id(pool: &SqlitePool, id: i64) -> sqlx::Result<Option<ModelRow>> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM llm_gateway_models WHERE id = ?"
    )))
    .bind(id)
    .fetch_optional(pool)
    .await
}

/// Inserts a row and returns its id. `tags_json` is the already-validated tag array.
pub(crate) async fn insert(
    pool: &SqlitePool,
    settings: &GatewayModelSettings,
    tags_json: &str,
    now: i64,
) -> sqlx::Result<i64> {
    let result = bind_settings(
        sqlx::query(
            "INSERT INTO llm_gateway_models (
                model_ref, vendor, model, display_name, enabled, tags_json,
                context_limit_tokens, max_tokens, reasoning_effort, temperature_percent,
                timeout_profile, first_byte_ms, idle_ms, max_total_ms, options_json,
                created_at, updated_at
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        ),
        settings,
        tags_json,
    )
    .bind(now)
    .bind(now)
    .execute(pool)
    .await?;
    Ok(result.last_insert_rowid())
}

/// Replaces every settings column of row `id`. Returns `false` when no row has that id.
pub(crate) async fn update(
    pool: &SqlitePool,
    id: i64,
    settings: &GatewayModelSettings,
    tags_json: &str,
    now: i64,
) -> sqlx::Result<bool> {
    let result = bind_settings(
        sqlx::query(
            "UPDATE llm_gateway_models SET
                model_ref = ?, vendor = ?, model = ?, display_name = ?, enabled = ?, tags_json = ?,
                context_limit_tokens = ?, max_tokens = ?, reasoning_effort = ?,
                temperature_percent = ?, timeout_profile = ?, first_byte_ms = ?, idle_ms = ?,
                max_total_ms = ?, options_json = ?, updated_at = ?
             WHERE id = ?",
        ),
        settings,
        tags_json,
    )
    .bind(now)
    .bind(id)
    .execute(pool)
    .await?;
    Ok(result.rows_affected() > 0)
}

/// Deletes row `id`. Returns `false` when no row has that id.
pub(crate) async fn delete(pool: &SqlitePool, id: i64) -> sqlx::Result<bool> {
    let result = sqlx::query("DELETE FROM llm_gateway_models WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(result.rows_affected() > 0)
}

/// Binds the 15 settings columns in the order that `insert` and `update` name them.
fn bind_settings<'q>(
    query: Query<'q, Sqlite, SqliteArguments>,
    settings: &'q GatewayModelSettings,
    tags_json: &'q str,
) -> Query<'q, Sqlite, SqliteArguments> {
    query
        .bind(settings.model_ref.model_key())
        .bind(settings.model_ref.vendor().as_str())
        .bind(settings.model_ref.model())
        .bind(settings.display_name.as_str())
        .bind(i64::from(settings.enabled))
        .bind(tags_json)
        .bind(settings.context_limit_tokens.map(i64::from))
        .bind(settings.max_tokens.map(i64::from))
        .bind(settings.reasoning_effort.as_deref())
        .bind(settings.temperature_percent.map(i64::from))
        .bind(settings.timeout_profile.as_deref())
        .bind(settings.first_byte_ms.map(i64::from))
        .bind(settings.idle_ms.map(i64::from))
        .bind(settings.max_total_ms.map(i64::from))
        .bind(settings.options_json.as_deref())
}
