//! Hourly usage per Inference API Key. Counters match `llm_usage_hourly`; metadata only.

use crate::database::{Database, DatabaseError, llm_usage::UsageCounts, map_sqlx_error};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct KeyUsageRow {
    pub(crate) api_key_id: i64,
    pub(crate) model_id: String,
    pub(crate) hour_start: i64,
    pub(crate) counts: UsageCounts,
}

impl Database {
    /// Adds the rows to their hourly buckets in one transaction.
    pub(crate) async fn upsert_inference_api_usage(
        &self,
        rows: &[KeyUsageRow],
    ) -> Result<(), DatabaseError> {
        if rows.is_empty() {
            return Ok(());
        }
        let mut transaction = self.pool().begin().await.map_err(map_sqlx_error)?;
        for row in rows {
            sqlx::query(
                "INSERT INTO inference_api_usage_hourly (
                    api_key_id, model_id, hour_start, requests, failures, unknown_usage,
                    input_tokens, output_tokens, cached_input_tokens, reasoning_tokens
                 ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
                 ON CONFLICT(api_key_id, model_id, hour_start) DO UPDATE SET
                    requests = inference_api_usage_hourly.requests + excluded.requests,
                    failures = inference_api_usage_hourly.failures + excluded.failures,
                    unknown_usage = inference_api_usage_hourly.unknown_usage + excluded.unknown_usage,
                    input_tokens = inference_api_usage_hourly.input_tokens + excluded.input_tokens,
                    output_tokens = inference_api_usage_hourly.output_tokens + excluded.output_tokens,
                    cached_input_tokens = inference_api_usage_hourly.cached_input_tokens + excluded.cached_input_tokens,
                    reasoning_tokens = inference_api_usage_hourly.reasoning_tokens + excluded.reasoning_tokens",
            )
            .bind(row.api_key_id)
            .bind(&row.model_id)
            .bind(row.hour_start)
            .bind(row.counts.requests)
            .bind(row.counts.failed_requests)
            .bind(row.counts.usage_unknown)
            .bind(row.counts.input_tokens)
            .bind(row.counts.output_tokens)
            .bind(row.counts.cached_input_tokens)
            .bind(row.counts.reasoning_tokens)
            .execute(&mut *transaction)
            .await
            .map_err(map_sqlx_error)?;
        }
        transaction.commit().await.map_err(map_sqlx_error)
    }
}
