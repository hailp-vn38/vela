//! Usage counters. The Inference API keys them by model ref, so a long model id such as
//! `openai_codex/<model>` moves to its canonical ref. The LLM usage is keyed by provider key, so a
//! migrated provider's counters move to its `gateway:` key. Counters that land on the same key add up.

use std::collections::BTreeMap;

use sqlx::SqlitePool;

use crate::services::llm_gateway::ModelRef;

/// Returns the number of rows changed.
pub(super) async fn canonicalize_inference_usage(pool: &SqlitePool) -> Result<usize, sqlx::Error> {
    let ids: Vec<String> =
        sqlx::query_scalar("SELECT DISTINCT model_id FROM inference_api_usage_hourly")
            .fetch_all(pool)
            .await?;
    let mut tx = pool.begin().await?;
    let mut changes = 0;
    for id in ids {
        let Ok(model_ref) = ModelRef::parse(&id) else {
            continue;
        };
        let canonical = model_ref.to_string();
        if model_ref.account().is_some() || canonical == id {
            continue;
        }
        changes += sqlx::query(
            "INSERT INTO inference_api_usage_hourly \
               (api_key_id, model_id, hour_start, requests, failures, unknown_usage, input_tokens, output_tokens, cached_input_tokens, reasoning_tokens) \
             SELECT api_key_id, ?1, hour_start, requests, failures, unknown_usage, input_tokens, output_tokens, cached_input_tokens, reasoning_tokens \
             FROM inference_api_usage_hourly WHERE model_id = ?2 AND true \
             ON CONFLICT (api_key_id, model_id, hour_start) DO UPDATE SET \
               requests = requests + excluded.requests, \
               failures = failures + excluded.failures, \
               unknown_usage = unknown_usage + excluded.unknown_usage, \
               input_tokens = input_tokens + excluded.input_tokens, \
               output_tokens = output_tokens + excluded.output_tokens, \
               cached_input_tokens = cached_input_tokens + excluded.cached_input_tokens, \
               reasoning_tokens = reasoning_tokens + excluded.reasoning_tokens",
        )
        .bind(&canonical)
        .bind(&id)
        .execute(&mut *tx)
        .await?
        .rows_affected() as usize;
        changes += sqlx::query("DELETE FROM inference_api_usage_hourly WHERE model_id = ?")
            .bind(&id)
            .execute(&mut *tx)
            .await?
            .rows_affected() as usize;
    }
    tx.commit().await?;
    Ok(changes)
}

/// Moves LLM usage from each legacy provider key to its `gateway:` key, with no provider id.
pub(super) async fn merge_llm_usage(
    pool: &SqlitePool,
    ref_map: &BTreeMap<String, String>,
) -> Result<usize, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let mut changes = 0;
    for (legacy, provider_ref) in ref_map {
        changes += sqlx::query(
            "INSERT INTO llm_usage_hourly \
               (provider_key, provider_id, model, source, hour_start, requests, failed_requests, usage_unknown, input_tokens, output_tokens, cached_input_tokens, reasoning_tokens) \
             SELECT ?1, NULL, model, source, hour_start, requests, failed_requests, usage_unknown, input_tokens, output_tokens, cached_input_tokens, reasoning_tokens \
             FROM llm_usage_hourly WHERE provider_key = ?2 AND true \
             ON CONFLICT (provider_key, model, source, hour_start) DO UPDATE SET \
               requests = requests + excluded.requests, \
               failed_requests = failed_requests + excluded.failed_requests, \
               usage_unknown = usage_unknown + excluded.usage_unknown, \
               input_tokens = input_tokens + excluded.input_tokens, \
               output_tokens = output_tokens + excluded.output_tokens, \
               cached_input_tokens = cached_input_tokens + excluded.cached_input_tokens, \
               reasoning_tokens = reasoning_tokens + excluded.reasoning_tokens",
        )
        .bind(provider_ref)
        .bind(legacy)
        .execute(&mut *tx)
        .await?
        .rows_affected() as usize;
        changes += sqlx::query("DELETE FROM llm_usage_hourly WHERE provider_key = ?")
            .bind(legacy)
            .execute(&mut *tx)
            .await?
            .rows_affected() as usize;
    }
    tx.commit().await?;
    Ok(changes)
}
