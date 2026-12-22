//! SQLite ownership for hourly LLM usage aggregates.

use super::{Database, DatabaseError, map_sqlx_error};
use sqlx::{FromRow, QueryBuilder, Sqlite};

pub const RETENTION_DAYS: i64 = 180;

#[derive(Clone, Debug, Default, PartialEq, Eq, FromRow, serde::Serialize)]
pub struct UsageCounts {
    pub requests: i64,
    pub failed_requests: i64,
    pub usage_unknown: i64,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cached_input_tokens: i64,
    pub reasoning_tokens: i64,
    /// Characters synthesized by Inference API speech. Only `inference_api_usage_hourly` has it.
    #[sqlx(default)]
    #[serde(skip)]
    pub input_characters: i64,
}

impl UsageCounts {
    pub fn add_assign(&mut self, other: &Self) {
        self.requests = self.requests.saturating_add(other.requests);
        self.failed_requests = self.failed_requests.saturating_add(other.failed_requests);
        self.usage_unknown = self.usage_unknown.saturating_add(other.usage_unknown);
        self.input_tokens = self.input_tokens.saturating_add(other.input_tokens);
        self.output_tokens = self.output_tokens.saturating_add(other.output_tokens);
        self.cached_input_tokens = self
            .cached_input_tokens
            .saturating_add(other.cached_input_tokens);
        self.reasoning_tokens = self.reasoning_tokens.saturating_add(other.reasoning_tokens);
        self.input_characters = self.input_characters.saturating_add(other.input_characters);
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UsageBucketRow {
    pub provider_key: String,
    pub provider_id: Option<i64>,
    pub model: String,
    pub source: String,
    pub hour_start: i64,
    pub counts: UsageCounts,
}

#[derive(Clone, Debug, PartialEq, Eq, FromRow)]
pub struct UsageGroupRow {
    pub key: String,
    #[sqlx(flatten)]
    pub counts: UsageCounts,
}

#[derive(Clone, Debug, PartialEq, Eq, FromRow)]
pub struct UsageSeriesRow {
    pub period_start: i64,
    #[sqlx(flatten)]
    pub counts: UsageCounts,
}

#[derive(Clone, Debug, PartialEq, Eq, FromRow)]
pub struct UsageProviderTotals {
    pub provider_key: String,
    pub provider_id: Option<i64>,
    #[sqlx(flatten)]
    pub counts: UsageCounts,
}

pub struct UsageDbFilter<'a> {
    pub since: i64,
    pub until: i64,
    pub provider_key: Option<&'a str>,
    pub daily: bool,
}

fn push_filter(query: &mut QueryBuilder<'_, Sqlite>, filter: &UsageDbFilter<'_>) {
    query
        .push(" WHERE hour_start >= ")
        .push_bind(filter.since)
        .push(" AND hour_start < ")
        .push_bind(filter.until);
    if let Some(provider_key) = filter.provider_key {
        query
            .push(" AND provider_key = ")
            .push_bind(provider_key.to_owned());
    }
}

fn push_counts_select(query: &mut QueryBuilder<'_, Sqlite>) {
    query.push(
        "SUM(requests) AS requests, SUM(failed_requests) AS failed_requests, \
         SUM(usage_unknown) AS usage_unknown, SUM(input_tokens) AS input_tokens, \
         SUM(output_tokens) AS output_tokens, SUM(cached_input_tokens) AS cached_input_tokens, \
         SUM(reasoning_tokens) AS reasoning_tokens",
    );
}

/// Adds one batch atomically. The unique bucket is accumulated rather than replaced.
pub async fn upsert_usage_buckets(
    database: &Database,
    rows: &[UsageBucketRow],
) -> Result<(), DatabaseError> {
    if rows.is_empty() {
        return Ok(());
    }
    let mut transaction = database.pool.begin().await.map_err(map_sqlx_error)?;
    for row in rows {
        sqlx::query(
            "INSERT INTO llm_usage_hourly (
                provider_key, provider_id, model, source, hour_start, requests,
                failed_requests, usage_unknown, input_tokens, output_tokens,
                cached_input_tokens, reasoning_tokens
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(provider_key, model, source, hour_start) DO UPDATE SET
                provider_id = COALESCE(llm_usage_hourly.provider_id, excluded.provider_id),
                requests = llm_usage_hourly.requests + excluded.requests,
                failed_requests = llm_usage_hourly.failed_requests + excluded.failed_requests,
                usage_unknown = llm_usage_hourly.usage_unknown + excluded.usage_unknown,
                input_tokens = llm_usage_hourly.input_tokens + excluded.input_tokens,
                output_tokens = llm_usage_hourly.output_tokens + excluded.output_tokens,
                cached_input_tokens = llm_usage_hourly.cached_input_tokens + excluded.cached_input_tokens,
                reasoning_tokens = llm_usage_hourly.reasoning_tokens + excluded.reasoning_tokens",
        )
        .bind(&row.provider_key)
        .bind(row.provider_id)
        .bind(&row.model)
        .bind(&row.source)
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

/// Returns the hour or UTC-day time series for the requested range.
pub async fn usage_series(
    database: &Database,
    filter: &UsageDbFilter<'_>,
) -> Result<Vec<UsageSeriesRow>, DatabaseError> {
    let period = if filter.daily {
        "hour_start - (hour_start % 86400)"
    } else {
        "hour_start"
    };
    let mut query = QueryBuilder::<Sqlite>::new("SELECT ");
    query.push(period).push(" AS period_start, ");
    push_counts_select(&mut query);
    query.push(" FROM llm_usage_hourly");
    push_filter(&mut query, filter);
    query.push(" GROUP BY period_start ORDER BY period_start ASC");
    query
        .build_query_as::<UsageSeriesRow>()
        .fetch_all(&database.pool)
        .await
        .map_err(map_sqlx_error)
}

/// Returns model and source breakdowns from the same bounded query range.
pub async fn usage_breakdown(
    database: &Database,
    filter: &UsageDbFilter<'_>,
) -> Result<(Vec<UsageGroupRow>, Vec<UsageGroupRow>), DatabaseError> {
    async fn grouped(
        database: &Database,
        filter: &UsageDbFilter<'_>,
        column: &'static str,
    ) -> Result<Vec<UsageGroupRow>, DatabaseError> {
        let mut query = QueryBuilder::<Sqlite>::new("SELECT ");
        query.push(column).push(" AS key, ");
        push_counts_select(&mut query);
        query.push(" FROM llm_usage_hourly");
        push_filter(&mut query, filter);
        query
            .push(" GROUP BY ")
            .push(column)
            .push(" ORDER BY ")
            .push(column);
        query
            .build_query_as::<UsageGroupRow>()
            .fetch_all(&database.pool)
            .await
            .map_err(map_sqlx_error)
    }

    Ok((
        grouped(database, filter, "model").await?,
        grouped(database, filter, "source").await?,
    ))
}

/// Totals used by provider-level summaries, grouped by stable public Provider key.
pub async fn usage_totals_by_provider(
    database: &Database,
    since: i64,
    until: i64,
) -> Result<Vec<UsageProviderTotals>, DatabaseError> {
    let mut query =
        QueryBuilder::<Sqlite>::new("SELECT provider_key, MAX(provider_id) AS provider_id, ");
    push_counts_select(&mut query);
    query
        .push(" FROM llm_usage_hourly WHERE hour_start >= ")
        .push_bind(since)
        .push(" AND hour_start < ")
        .push_bind(until)
        .push(" GROUP BY provider_key ORDER BY provider_key");
    query
        .build_query_as::<UsageProviderTotals>()
        .fetch_all(&database.pool)
        .await
        .map_err(map_sqlx_error)
}

/// Deletes rows strictly older than an absolute UTC-hour cutoff.
pub async fn delete_usage_before(
    database: &Database,
    hour_start: i64,
) -> Result<u64, DatabaseError> {
    sqlx::query("DELETE FROM llm_usage_hourly WHERE hour_start < ?")
        .bind(hour_start)
        .execute(&database.pool)
        .await
        .map(|result| result.rows_affected())
        .map_err(map_sqlx_error)
}

impl Database {
    pub async fn delete_usage_before(&self, hour_start: i64) -> Result<u64, DatabaseError> {
        delete_usage_before(self, hour_start).await
    }
}
