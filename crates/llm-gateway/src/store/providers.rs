//! `llm` rows of `providers` that the gateway reads to find the bindings it serves.
use sqlx::SqlitePool;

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
