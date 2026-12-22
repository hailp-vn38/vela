use super::super::*;
use crate::database::llm_usage::UsageCounts;
use axum::extract::Query;
use serde_json::{Map, Value};
use std::collections::BTreeMap;

const HOUR: i64 = 60 * 60;
const DAY: i64 = 24 * HOUR;

#[derive(Deserialize)]
pub(in crate::app::admin) struct UsageQuery {
    range: Option<String>,
    bucket: Option<String>,
    key_id: Option<i64>,
}

/// The buckets of one usage request. `since` is the start of the first bucket.
struct Window {
    range: &'static str,
    bucket: &'static str,
    width: i64,
    buckets: i64,
    since: i64,
}

fn window(query: &UsageQuery, now: i64) -> Result<Window, &'static str> {
    let (range, seconds) = match query.range.as_deref().unwrap_or("24h") {
        "24h" => ("24h", DAY),
        "7d" => ("7d", 7 * DAY),
        "30d" => ("30d", 30 * DAY),
        _ => return Err("invalid_range"),
    };
    let bucket = match (query.bucket.as_deref(), range) {
        (None, "24h") | (Some("hour"), _) => "hour",
        (None, _) | (Some("day"), _) => "day",
        _ => return Err("invalid_bucket"),
    };
    if bucket == "hour" && range == "30d" {
        return Err("invalid_bucket");
    }
    let width = if bucket == "hour" { HOUR } else { DAY };
    let buckets = seconds / width;
    let current = now.div_euclid(width) * width;
    Ok(Window {
        range,
        bucket,
        width,
        buckets,
        since: current - (buckets - 1) * width,
    })
}

fn counts_json(counts: &UsageCounts) -> Map<String, Value> {
    let mut fields = Map::new();
    fields.insert("requests".into(), counts.requests.into());
    fields.insert("failures".into(), counts.failed_requests.into());
    fields.insert("unknown_usage".into(), counts.usage_unknown.into());
    fields.insert("input_tokens".into(), counts.input_tokens.into());
    fields.insert("output_tokens".into(), counts.output_tokens.into());
    fields.insert(
        "cached_input_tokens".into(),
        counts.cached_input_tokens.into(),
    );
    fields.insert("reasoning_tokens".into(), counts.reasoning_tokens.into());
    fields.insert("input_characters".into(), counts.input_characters.into());
    fields
}

fn with_counts(mut head: Map<String, Value>, counts: &UsageCounts) -> Value {
    head.extend(counts_json(counts));
    Value::Object(head)
}

pub(in crate::app::admin) async fn usage(
    State(state): State<AppState>,
    Query(query): Query<UsageQuery>,
    request: Request,
) -> Response {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or_default();
    let window = match window(&query, now) {
        Ok(v) => v,
        Err(code) => return error(&request, StatusCode::UNPROCESSABLE_ENTITY, code),
    };
    let database = match database(&state) {
        Ok(v) => v,
        Err(e) => return e,
    };
    if let Some(key_id) = query.key_id {
        match database.inference_api_key_exists(key_id).await {
            Ok(true) => {}
            Ok(false) => return error(&request, StatusCode::NOT_FOUND, "key_not_found"),
            Err(cause) => return sql_error(&request, &cause),
        }
    }
    // Pending counters reach SQLite first, so the read includes the RAM tail.
    if state.inference_api.flush_usage().await.is_err() {
        return error(
            &request,
            StatusCode::SERVICE_UNAVAILABLE,
            "database_unavailable",
        );
    }
    let daily = window.bucket == "day";
    let series = match database
        .inference_api_usage_series(window.since, daily, query.key_id)
        .await
    {
        Ok(rows) => rows,
        Err(cause) => return sql_error(&request, &cause),
    };
    let by_key = match database
        .inference_api_usage_by_key(window.since, query.key_id)
        .await
    {
        Ok(rows) => rows,
        Err(cause) => return sql_error(&request, &cause),
    };
    let by_model = match database
        .inference_api_usage_by_model(window.since, query.key_id)
        .await
    {
        Ok(rows) => rows,
        Err(cause) => return sql_error(&request, &cause),
    };

    let series: BTreeMap<i64, UsageCounts> = series
        .into_iter()
        .map(|row| (row.period_start, row.counts))
        .collect();
    // Every bucket of the window is present, empty ones as zeros, so charts have no holes.
    let series: Vec<Value> = (0..window.buckets)
        .map(|index| {
            let start = window.since + index * window.width;
            let counts = series.get(&start).cloned().unwrap_or_default();
            let mut head = Map::new();
            head.insert("bucket_start".into(), start.into());
            with_counts(head, &counts)
        })
        .collect();
    let mut totals = UsageCounts::default();
    for row in &by_model {
        totals.add_assign(&row.counts);
    }

    Json(serde_json::json!({
        "usage": {
            "range": window.range,
            "bucket": window.bucket,
            "totals": with_counts(Map::new(), &totals),
            "series": series,
            "by_key": by_key.iter().map(|row| {
                let mut head = Map::new();
                head.insert("api_key_id".into(), row.api_key_id.into());
                head.insert("name".into(), row.name.clone().into());
                head.insert("revoked".into(), (row.revoked != 0).into());
                with_counts(head, &row.counts)
            }).collect::<Vec<_>>(),
            "by_model": by_model.iter().map(|row| {
                let mut head = Map::new();
                head.insert("model_id".into(), row.model_id.clone().into());
                with_counts(head, &row.counts)
            }).collect::<Vec<_>>(),
        },
    }))
    .into_response()
}
