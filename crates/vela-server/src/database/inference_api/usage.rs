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
                    input_tokens, output_tokens, cached_input_tokens, reasoning_tokens,
                    input_characters
                 ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
                 ON CONFLICT(api_key_id, model_id, hour_start) DO UPDATE SET
                    requests = inference_api_usage_hourly.requests + excluded.requests,
                    failures = inference_api_usage_hourly.failures + excluded.failures,
                    unknown_usage = inference_api_usage_hourly.unknown_usage + excluded.unknown_usage,
                    input_tokens = inference_api_usage_hourly.input_tokens + excluded.input_tokens,
                    output_tokens = inference_api_usage_hourly.output_tokens + excluded.output_tokens,
                    cached_input_tokens = inference_api_usage_hourly.cached_input_tokens + excluded.cached_input_tokens,
                    reasoning_tokens = inference_api_usage_hourly.reasoning_tokens + excluded.reasoning_tokens,
                    input_characters = inference_api_usage_hourly.input_characters + excluded.input_characters",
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
            .bind(row.counts.input_characters)
            .execute(&mut *transaction)
            .await
            .map_err(map_sqlx_error)?;
        }
        transaction.commit().await.map_err(map_sqlx_error)
    }
}

/// One bucket of the Admin usage series; `period_start` is an hour or a UTC day start.
#[derive(Clone, Debug, sqlx::FromRow)]
pub(crate) struct UsageSeriesRow {
    pub(crate) period_start: i64,
    #[sqlx(flatten)]
    pub(crate) counts: UsageCounts,
}

/// Usage of one key over the window. `revoked` is 1 when the key is revoked.
#[derive(Clone, Debug, sqlx::FromRow)]
pub(crate) struct KeyUsageTotalRow {
    pub(crate) api_key_id: i64,
    pub(crate) name: String,
    pub(crate) revoked: i64,
    #[sqlx(flatten)]
    pub(crate) counts: UsageCounts,
}

/// Usage of one API Model Id over the window.
#[derive(Clone, Debug, sqlx::FromRow)]
pub(crate) struct ModelUsageTotalRow {
    pub(crate) model_id: String,
    #[sqlx(flatten)]
    pub(crate) counts: UsageCounts,
}

const COUNT_SUMS: &str = "SUM(requests) AS requests, SUM(failures) AS failed_requests, \
     SUM(unknown_usage) AS usage_unknown, SUM(input_tokens) AS input_tokens, \
     SUM(output_tokens) AS output_tokens, SUM(cached_input_tokens) AS cached_input_tokens, \
     SUM(reasoning_tokens) AS reasoning_tokens, SUM(input_characters) AS input_characters";

impl Database {
    /// Hourly or UTC-daily sums from `since` on, optionally for one key. Buckets without rows are absent.
    pub(crate) async fn inference_api_usage_series(
        &self,
        since: i64,
        daily: bool,
        key_id: Option<i64>,
    ) -> Result<Vec<UsageSeriesRow>, sqlx::Error> {
        let period = if daily {
            "hour_start - (hour_start % 86400)"
        } else {
            "hour_start"
        };
        let sql = format!(
            "SELECT {period} AS period_start, {COUNT_SUMS} FROM inference_api_usage_hourly
             WHERE hour_start >= ? AND (? IS NULL OR api_key_id = ?)
             GROUP BY period_start ORDER BY period_start ASC"
        );
        sqlx::query_as(sqlx::AssertSqlSafe(sql.as_str()))
            .bind(since)
            .bind(key_id)
            .bind(key_id)
            .fetch_all(&self.pool)
            .await
    }

    /// Per-key sums from `since` on, most tokens first. Revoked keys stay in the result.
    pub(crate) async fn inference_api_usage_by_key(
        &self,
        since: i64,
        key_id: Option<i64>,
    ) -> Result<Vec<KeyUsageTotalRow>, sqlx::Error> {
        let sql = format!(
            "SELECT u.api_key_id AS api_key_id, k.name AS name,
                    (k.revoked_at IS NOT NULL) AS revoked, {COUNT_SUMS}
             FROM inference_api_usage_hourly u
             JOIN inference_api_keys k ON k.id = u.api_key_id
             WHERE u.hour_start >= ? AND (? IS NULL OR u.api_key_id = ?)
             GROUP BY u.api_key_id
             ORDER BY SUM(u.input_tokens) + SUM(u.output_tokens) DESC, u.api_key_id ASC"
        );
        sqlx::query_as(sqlx::AssertSqlSafe(sql.as_str()))
            .bind(since)
            .bind(key_id)
            .bind(key_id)
            .fetch_all(&self.pool)
            .await
    }

    /// Per-model sums from `since` on, most tokens first.
    pub(crate) async fn inference_api_usage_by_model(
        &self,
        since: i64,
        key_id: Option<i64>,
    ) -> Result<Vec<ModelUsageTotalRow>, sqlx::Error> {
        let sql = format!(
            "SELECT model_id, {COUNT_SUMS} FROM inference_api_usage_hourly
             WHERE hour_start >= ? AND (? IS NULL OR api_key_id = ?)
             GROUP BY model_id
             ORDER BY SUM(input_tokens) + SUM(output_tokens) DESC, model_id ASC"
        );
        sqlx::query_as(sqlx::AssertSqlSafe(sql.as_str()))
            .bind(since)
            .bind(key_id)
            .bind(key_id)
            .fetch_all(&self.pool)
            .await
    }

    pub(crate) async fn inference_api_key_exists(&self, key_id: i64) -> Result<bool, sqlx::Error> {
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM inference_api_keys WHERE id = ?")
            .bind(key_id)
            .fetch_one(&self.pool)
            .await?;
        Ok(count > 0)
    }

    /// Keys that can still authenticate: enabled and not revoked.
    pub(crate) async fn count_active_inference_api_keys(&self) -> Result<i64, sqlx::Error> {
        sqlx::query_scalar(
            "SELECT COUNT(*) FROM inference_api_keys WHERE enabled = 1 AND revoked_at IS NULL",
        )
        .fetch_one(&self.pool)
        .await
    }
}
