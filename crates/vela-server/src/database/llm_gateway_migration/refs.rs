//! Rewrites the provider refs the database stores, in one transaction. A migrated `providers` row
//! is disabled, not deleted, so it stays available as a way back (issue 09 removes it).

use std::collections::BTreeMap;

use sqlx::{Sqlite, SqlitePool, Transaction};

use super::files::rewrite_refs_in_json;

const CONFIG_PREFIX: &str = "config:llm:";

/// Returns the number of rows and values changed.
pub(super) async fn rewrite_database_refs(
    pool: &SqlitePool,
    ref_map: &BTreeMap<String, String>,
) -> Result<usize, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let mut changes = 0;
    for (legacy, provider_ref) in ref_map {
        let bare = provider_ref.strip_prefix("gateway:").unwrap_or(provider_ref);
        let model_key = bare.split('@').next().unwrap_or(bare);
        changes += rewrite_settings(&mut tx, legacy, provider_ref).await?;
        if let Some(instance) = legacy.strip_prefix(CONFIG_PREFIX) {
            changes += sqlx::query(
                "UPDATE template_provider_bindings SET provider_source = 'gateway', provider_id = NULL, config_provider_key = ? \
                 WHERE provider_source = 'config' AND provider_type = 'llm' AND config_provider_key = ?",
            )
            .bind(bare)
            .bind(instance)
            .execute(&mut *tx)
            .await?
            .rows_affected() as usize;
            continue;
        }
        let Some(provider_id) =
            sqlx::query_scalar::<_, i64>("SELECT id FROM providers WHERE key = ?")
                .bind(legacy)
                .fetch_optional(&mut *tx)
                .await?
        else {
            continue;
        };
        changes += sqlx::query(
            "UPDATE template_provider_bindings SET provider_source = 'gateway', provider_id = NULL, config_provider_key = ? \
             WHERE provider_source = 'database' AND provider_type = 'llm' AND provider_id = ?",
        )
        .bind(bare)
        .bind(provider_id)
        .execute(&mut *tx)
        .await?
        .rows_affected() as usize;
        let moved = sqlx::query(
            "UPDATE inference_api_aliases SET model_ref = ? \
             WHERE provider_id = ? AND model_ref IS NULL \
               AND NOT EXISTS (SELECT 1 FROM inference_api_aliases WHERE model_ref = ?)",
        )
        .bind(model_key)
        .bind(provider_id)
        .bind(model_key)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        changes += moved as usize;
        if moved == 0 {
            let kept: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM inference_api_aliases WHERE provider_id = ? AND model_ref IS NULL",
            )
            .bind(provider_id)
            .fetch_one(&mut *tx)
            .await?;
            if kept > 0 {
                tracing::warn!(
                    legacy_ref = %legacy,
                    model_ref = %model_key,
                    "llm gateway migration left an API model alias unset: its model already has one"
                );
            }
        }
        changes += sqlx::query("UPDATE providers SET enabled = 0 WHERE id = ? AND enabled = 1")
            .bind(provider_id)
            .execute(&mut *tx)
            .await?
            .rows_affected() as usize;
    }
    changes += rewrite_job_routes(&mut tx, ref_map).await?;
    tx.commit().await?;
    Ok(changes)
}

/// The settings columns that hold one provider ref each.
async fn rewrite_settings(
    tx: &mut Transaction<'_, Sqlite>,
    legacy: &str,
    provider_ref: &str,
) -> Result<usize, sqlx::Error> {
    let mut changes = 0;
    for sql in [
        "UPDATE background_settings SET orchestrator_llm_provider = ? WHERE orchestrator_llm_provider = ?",
        "UPDATE background_settings SET worker_llm_provider = ? WHERE worker_llm_provider = ?",
        "UPDATE knowledge_processing_settings SET analysis_provider_ref = ? WHERE analysis_provider_ref = ?",
    ] {
        changes += sqlx::query(sql)
            .bind(provider_ref)
            .bind(legacy)
            .execute(&mut **tx)
            .await?
            .rows_affected() as usize;
    }
    Ok(changes)
}

/// Routes saved on job sessions name the providers that ran them.
async fn rewrite_job_routes(
    tx: &mut Transaction<'_, Sqlite>,
    ref_map: &BTreeMap<String, String>,
) -> Result<usize, sqlx::Error> {
    let rows: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT job_id, session_id, provider_route_json FROM job_agent_sessions WHERE provider_route_json IS NOT NULL",
    )
    .fetch_all(&mut **tx)
    .await?;
    let mut changes = 0;
    for (job_id, session_id, route) in rows {
        let Ok(mut value) = serde_json::from_str::<serde_json::Value>(&route) else {
            continue;
        };
        let rewritten = rewrite_refs_in_json(&mut value, ref_map);
        if rewritten == 0 {
            continue;
        }
        changes += rewritten;
        sqlx::query(
            "UPDATE job_agent_sessions SET provider_route_json = ? WHERE job_id = ? AND session_id = ?",
        )
        .bind(value.to_string())
        .bind(job_id)
        .bind(session_id)
        .execute(&mut **tx)
        .await?;
    }
    Ok(changes)
}
