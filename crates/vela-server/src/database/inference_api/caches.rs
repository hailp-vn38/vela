//! Reads behind the Inference API's in-memory key and model caches.
use sqlx::SqlitePool;

/// model_ref, alias, for the aliases of gateway models. Aliases of legacy provider rows have no
/// model ref yet and are skipped.
pub(crate) async fn aliases(pool: &SqlitePool) -> sqlx::Result<Vec<(String, String)>> {
    sqlx::query_as(
        "SELECT model_ref, alias FROM inference_api_aliases WHERE model_ref IS NOT NULL ORDER BY alias",
    )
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
