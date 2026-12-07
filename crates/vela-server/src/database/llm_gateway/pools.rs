//! `llm` rows of `providers` that the gateway pools.
use sqlx::{SqliteConnection, SqlitePool};

/// key, name, config_json of every `llm` provider.
pub(crate) async fn list_llm_configs(
    pool: &SqlitePool,
) -> sqlx::Result<Vec<(String, String, String)>> {
    sqlx::query_as(
        "SELECT key, name, config_json FROM providers WHERE type = 'llm' ORDER BY id ASC",
    )
    .fetch_all(pool)
    .await
}

/// id, key, name, adapter, config_json, enabled, revision, created_at, updated_at,
/// template_usage_count.
pub(crate) type PoolModelRow = (i64, String, String, String, String, i64, i64, i64, i64, i64);

pub(crate) async fn list_models(pool: &SqlitePool) -> sqlx::Result<Vec<PoolModelRow>> {
    sqlx::query_as(
        "SELECT \
            p.id, \
            p.key, \
            p.name, \
            p.adapter, \
            p.config_json, \
            p.enabled, \
            p.revision, \
            p.created_at, \
            p.updated_at, \
            (SELECT COUNT(*) FROM template_provider_bindings b WHERE b.provider_id = p.id) AS template_usage_count \
         FROM providers p \
         WHERE p.type = 'llm' \
         ORDER BY p.id ASC",
    )
    .fetch_all(pool)
    .await
}

pub(crate) struct NewModel<'a> {
    pub key: &'a str,
    pub name: &'a str,
    pub config_json: &'a str,
    pub enabled: i64,
    pub now: i64,
}

/// Inserts a gateway-backed `llm` provider and returns its id.
pub(crate) async fn insert_model(
    conn: &mut SqliteConnection,
    model: NewModel<'_>,
) -> sqlx::Result<i64> {
    let inserted = sqlx::query(
        "INSERT INTO providers (key, name, type, adapter, config_json, credential_json, enabled, revision, created_at, updated_at) \
         VALUES (?, ?, 'llm', 'llm_gateway', ?, NULL, ?, 1, ?, ?)",
    )
    .bind(model.key)
    .bind(model.name)
    .bind(model.config_json)
    .bind(model.enabled)
    .bind(model.now)
    .bind(model.now)
    .execute(conn)
    .await?;
    Ok(inserted.last_insert_rowid())
}

/// id, name, adapter, config_json, enabled, revision.
pub(crate) type ExistingModelRow = (i64, String, String, String, i64, i64);

pub(crate) async fn find_model(
    pool: &SqlitePool,
    key: &str,
) -> sqlx::Result<Option<ExistingModelRow>> {
    sqlx::query_as(
        "SELECT id, name, adapter, config_json, enabled, revision FROM providers WHERE key = ? AND type = 'llm'",
    )
    .bind(key)
    .fetch_optional(pool)
    .await
}

pub(crate) struct ModelUpdate<'a> {
    pub name: &'a str,
    pub config_json: &'a str,
    pub enabled: i64,
    pub now: i64,
}

pub(crate) async fn update_model(
    conn: &mut SqliteConnection,
    id: i64,
    update: ModelUpdate<'_>,
) -> sqlx::Result<()> {
    sqlx::query(
        "UPDATE providers \
         SET name = ?, config_json = ?, enabled = ?, revision = revision + 1, updated_at = ? \
         WHERE id = ?",
    )
    .bind(update.name)
    .bind(update.config_json)
    .bind(update.enabled)
    .bind(update.now)
    .bind(id)
    .execute(conn)
    .await?;
    Ok(())
}

/// id, config_json, revision.
pub(crate) async fn find_model_for_delete(
    pool: &SqlitePool,
    key: &str,
) -> sqlx::Result<Option<(i64, String, i64)>> {
    sqlx::query_as("SELECT id, config_json, revision FROM providers WHERE key = ? AND type = 'llm'")
        .bind(key)
        .fetch_optional(pool)
        .await
}

/// Keys of the templates bound to a provider, sorted.
pub(crate) async fn bound_template_keys(
    conn: &mut SqliteConnection,
    provider_id: i64,
) -> sqlx::Result<Vec<String>> {
    sqlx::query_scalar(
        "SELECT t.key \
         FROM template_provider_bindings b \
         JOIN agent_templates t ON t.id = b.template_id \
         WHERE b.provider_id = ? \
         ORDER BY t.key ASC",
    )
    .bind(provider_id)
    .fetch_all(conn)
    .await
}

/// Returns whether the row existed.
pub(crate) async fn delete_model(conn: &mut SqliteConnection, id: i64) -> sqlx::Result<bool> {
    let deleted = sqlx::query("DELETE FROM providers WHERE id = ?")
        .bind(id)
        .execute(conn)
        .await?;
    Ok(deleted.rows_affected() == 1)
}
