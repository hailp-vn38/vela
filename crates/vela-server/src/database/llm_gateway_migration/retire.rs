//! Retires the legacy provider rows this run converted. It runs after every ref has moved, and in
//! one transaction: the API alias table is rebuilt on `model_ref` first, then the converted rows
//! are deleted. The rebuild drops the `provider_id` foreign key, so a delete cannot cascade into an
//! alias. Both steps wait while an alias still has no model ref, so no alias is lost.

use std::collections::BTreeMap;

use sqlx::{Sqlite, SqlitePool, Transaction};

/// SQLite reports a restricting foreign key with an extended code that varies by build, so the
/// message is the stable test.
const FOREIGN_KEY_VIOLATION: &str = "FOREIGN KEY constraint failed";

/// Returns the number of rows changed. Zero means the rebuild and the delete had nothing to do.
pub(super) async fn retire_converted_rows(
    pool: &SqlitePool,
    ref_map: &BTreeMap<String, String>,
) -> Result<usize, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let mut changes = 0;
    if rebuild_aliases(&mut tx, &mut changes).await? {
        changes += delete_converted_rows(&mut tx, ref_map).await?;
    }
    tx.commit().await?;
    Ok(changes)
}

/// Drops the aliases whose `provider_id` names no provider row. The provider-removal migration
/// (0155) deletes providers with foreign keys off, so an alias that named one keeps a
/// `provider_id` that names nothing: the row `ON DELETE CASCADE` would have removed. Once the
/// rebuild has dropped the column there is nothing to do, so the check comes first.
pub(crate) async fn drop_orphaned_aliases(pool: &SqlitePool) -> Result<usize, sqlx::Error> {
    if !aliases_have_provider_id(pool).await? {
        return Ok(0);
    }
    let result = sqlx::query(
        "DELETE FROM inference_api_aliases \
         WHERE provider_id IS NOT NULL AND provider_id NOT IN (SELECT id FROM providers)",
    )
    .execute(pool)
    .await?;
    Ok(result.rows_affected() as usize)
}

/// Whether `inference_api_aliases` still has the `provider_id` column the rebuild drops.
async fn aliases_have_provider_id<'e, E>(executor: E) -> Result<bool, sqlx::Error>
where
    E: sqlx::Executor<'e, Database = Sqlite>,
{
    let count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM pragma_table_info('inference_api_aliases') WHERE name = 'provider_id'",
    )
    .fetch_one(executor)
    .await?;
    Ok(count > 0)
}

/// Rebuilds `inference_api_aliases` on `model_ref`. Returns `false` when it waits for an unmapped
/// alias. Returns `true` when the table is ready, whether it was just rebuilt or already was.
async fn rebuild_aliases(
    tx: &mut Transaction<'_, Sqlite>,
    changes: &mut usize,
) -> Result<bool, sqlx::Error> {
    if !aliases_have_provider_id(&mut **tx).await? {
        return Ok(true);
    }
    let unmapped: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM inference_api_aliases WHERE model_ref IS NULL")
            .fetch_one(&mut **tx)
            .await?;
    if unmapped > 0 {
        tracing::warn!(
            aliases = unmapped,
            "llm gateway migration waits to rebuild the API model aliases: an alias has no model ref"
        );
        return Ok(false);
    }
    sqlx::query(
        "CREATE TABLE inference_api_aliases_next (\
            alias TEXT PRIMARY KEY,\
            model_ref TEXT NOT NULL UNIQUE REFERENCES llm_gateway_models(model_ref) ON DELETE CASCADE ON UPDATE CASCADE,\
            created_at INTEGER NOT NULL\
        )",
    )
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        "INSERT INTO inference_api_aliases_next (alias, model_ref, created_at) \
         SELECT alias, model_ref, created_at FROM inference_api_aliases",
    )
    .execute(&mut **tx)
    .await?;
    sqlx::query("DROP TABLE inference_api_aliases")
        .execute(&mut **tx)
        .await?;
    sqlx::query("ALTER TABLE inference_api_aliases_next RENAME TO inference_api_aliases")
        .execute(&mut **tx)
        .await?;
    *changes += 1;
    Ok(true)
}

/// Deletes the provider rows that this run converted. A row that another table still references
/// through a restricting foreign key stays, with a warning, and the rest still go.
async fn delete_converted_rows(
    tx: &mut Transaction<'_, Sqlite>,
    ref_map: &BTreeMap<String, String>,
) -> Result<usize, sqlx::Error> {
    let mut changes = 0;
    for legacy in ref_map.keys() {
        match sqlx::query("DELETE FROM providers WHERE key = ?")
            .bind(legacy)
            .execute(&mut **tx)
            .await
        {
            Ok(result) => changes += result.rows_affected() as usize,
            Err(error) if is_foreign_key_violation(&error) => {
                tracing::warn!(
                    legacy_ref = %legacy,
                    "llm gateway migration kept a converted provider row that is still referenced"
                );
            }
            Err(error) => return Err(error),
        }
    }
    Ok(changes)
}

fn is_foreign_key_violation(error: &sqlx::Error) -> bool {
    error
        .as_database_error()
        .is_some_and(|database| database.message().contains(FOREIGN_KEY_VIOLATION))
}
