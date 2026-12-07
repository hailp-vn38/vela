//! Reads behind the Inference API's in-memory key and model caches.
use sqlx::SqlitePool;

/// Fingerprint inputs of the model catalog: every `llm` provider and every alias, one per line.
pub(crate) async fn catalog_version_inputs(pool: &SqlitePool) -> sqlx::Result<(String, String)> {
    let providers: String = sqlx::query_scalar(
        "SELECT COALESCE(group_concat(key || ':' || revision || ':' || enabled || ':' || config_json, char(10)), '') \
         FROM (SELECT key, revision, enabled, config_json FROM providers WHERE type = 'llm' ORDER BY key)",
    )
    .fetch_one(pool)
    .await?;
    let aliases: String = sqlx::query_scalar(
        "SELECT COALESCE(group_concat(alias || ':' || provider_id || ':' || created_at, char(10)), '') \
         FROM (SELECT alias, provider_id, created_at FROM inference_api_aliases ORDER BY alias)",
    )
    .fetch_one(pool)
    .await?;
    Ok((providers, aliases))
}

/// provider_id, alias.
pub(crate) async fn aliases(pool: &SqlitePool) -> sqlx::Result<Vec<(i64, String)>> {
    sqlx::query_as("SELECT provider_id, alias FROM inference_api_aliases")
        .fetch_all(pool)
        .await
}

/// key_hash, id, enabled.
pub(crate) async fn key_hashes(pool: &SqlitePool) -> sqlx::Result<Vec<(String, i64, i64)>> {
    sqlx::query_as("SELECT key_hash, id, enabled FROM inference_api_keys")
        .fetch_all(pool)
        .await
}

pub(crate) async fn touch_key(pool: &SqlitePool, key_id: i64, time: i64) -> sqlx::Result<()> {
    sqlx::query("UPDATE inference_api_keys SET last_used_at = ? WHERE id = ?")
        .bind(time)
        .bind(key_id)
        .execute(pool)
        .await?;
    Ok(())
}
