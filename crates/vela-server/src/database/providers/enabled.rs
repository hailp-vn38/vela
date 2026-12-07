//! Enabled providers of one type, as the Agent settings catalog lists them.

/// key, name, adapter, config_json, credential_json.
pub(crate) type EnabledProviderRow = (String, String, String, String, Option<String>);

pub(crate) async fn of_type(
    pool: &sqlx::SqlitePool,
    kind: &str,
) -> sqlx::Result<Vec<EnabledProviderRow>> {
    sqlx::query_as(
        "SELECT key, name, adapter, config_json, credential_json FROM providers WHERE type=?1 AND enabled=1 ORDER BY id",
    )
    .bind(kind)
    .fetch_all(pool)
    .await
}
