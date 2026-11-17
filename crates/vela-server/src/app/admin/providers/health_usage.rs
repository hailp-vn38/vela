//! Admin read and manual-check routes for provider health and LLM usage.

use super::*;
use crate::{
    database::providers::Provider,
    providers::config_catalog::ProviderRef,
    services::llm_usage::{UsageBucket, UsageFilter},
};

pub(crate) async fn get_health(State(state): State<AppState>) -> Response {
    let snapshot = state.provider_health.snapshot();
    Json(snapshot.borrow().as_ref().clone()).into_response()
}

pub(crate) async fn check_health(
    State(state): State<AppState>,
    Path(key): Path<String>,
    request: Request,
) -> Response {
    let (provider, provider_ref) = match resolve_provider(&state, &key).await {
        Ok(value) => value,
        Err(cause) => return resolve_provider_error(&request, cause),
    };
    if provider.enabled == 0 {
        return error(&request, StatusCode::CONFLICT, "provider_disabled");
    }
    Json(state.provider_health.check_now(&provider_ref).await).into_response()
}

pub(crate) async fn provider_usage(
    State(state): State<AppState>,
    Path(key): Path<String>,
    Query(query): Query<RangeQuery>,
    request: Request,
) -> Response {
    let (provider, _) = match resolve_provider(&state, &key).await {
        Ok(value) => value,
        Err(cause) => return resolve_provider_error(&request, cause),
    };
    if provider.kind != "llm" {
        return error(&request, StatusCode::BAD_REQUEST, "provider_kind_not_llm");
    }
    let Some(ledger) = state.llm_usage.as_ref() else {
        return error(
            &request,
            StatusCode::SERVICE_UNAVAILABLE,
            "usage_unavailable",
        );
    };
    let (since, until) = match query.bounds() {
        Ok(bounds) => bounds,
        Err(()) => return error(&request, StatusCode::BAD_REQUEST, "invalid_query"),
    };
    let bucket = match query.bucket.as_deref().unwrap_or("hour") {
        "hour" => UsageBucket::Hour,
        "day" => UsageBucket::Day,
        _ => return error(&request, StatusCode::BAD_REQUEST, "invalid_query"),
    };
    match ledger
        .query(UsageFilter {
            since,
            until,
            bucket,
            provider_key: Some(provider.key),
        })
        .await
    {
        Ok(report) => Json(report).into_response(),
        Err(_) => error(
            &request,
            StatusCode::SERVICE_UNAVAILABLE,
            "usage_unavailable",
        ),
    }
}

pub(crate) async fn usage_summary(
    State(state): State<AppState>,
    Query(query): Query<RangeQuery>,
    request: Request,
) -> Response {
    let Some(ledger) = state.llm_usage.as_ref() else {
        return error(
            &request,
            StatusCode::SERVICE_UNAVAILABLE,
            "usage_unavailable",
        );
    };
    let (since, until) = match query.bounds() {
        Ok(bounds) => bounds,
        Err(()) => return error(&request, StatusCode::BAD_REQUEST, "invalid_query"),
    };
    match ledger.totals_by_provider(since, until).await {
        Ok(items) => Json(serde_json::json!({
            "range": query.range,
            "since": since,
            "until": until,
            "items": items,
        }))
        .into_response(),
        Err(_) => error(
            &request,
            StatusCode::SERVICE_UNAVAILABLE,
            "usage_unavailable",
        ),
    }
}

#[derive(Deserialize)]
pub(crate) struct RangeQuery {
    range: Option<String>,
    bucket: Option<String>,
}

impl RangeQuery {
    fn bounds(&self) -> Result<(i64, i64), ()> {
        let seconds = match self.range.as_deref() {
            Some("24h") => 24 * 60 * 60,
            Some("7d") => 7 * 24 * 60 * 60,
            Some("30d") => 30 * 24 * 60 * 60,
            _ => return Err(()),
        };
        let until = chrono::Utc::now().timestamp();
        Ok((until.saturating_sub(seconds), until))
    }
}

pub(super) async fn resolve_provider(
    state: &AppState,
    key: &str,
) -> Result<(Provider, ProviderRef), ResolveProviderError> {
    if key.starts_with("config:") {
        let provider_ref =
            ProviderRef::parse(key, None).map_err(|()| ResolveProviderError::NotFound)?;
        let snapshot = provider_ref
            .snapshot(&state.config)
            .map_err(|()| ResolveProviderError::NotFound)?;
        return Ok((
            crate::providers::config_catalog::public_provider(&snapshot),
            provider_ref,
        ));
    }
    let database = state
        .database
        .as_deref()
        .ok_or(ResolveProviderError::DatabaseUnavailable)?;
    let provider = crate::database::providers::provider_by(database, key)
        .await
        .map_err(ResolveProviderError::Database)?;
    let provider_ref = ProviderRef::parse(key, Some(&provider.kind))
        .map_err(|()| ResolveProviderError::NotFound)?;
    Ok((provider, provider_ref))
}

pub(super) enum ResolveProviderError {
    NotFound,
    DatabaseUnavailable,
    Database(sqlx::Error),
}

fn resolve_provider_error(request: &Request, cause: ResolveProviderError) -> Response {
    match cause {
        ResolveProviderError::NotFound => error(request, StatusCode::NOT_FOUND, "not_found"),
        ResolveProviderError::DatabaseUnavailable => error(
            request,
            StatusCode::SERVICE_UNAVAILABLE,
            "database_unavailable",
        ),
        ResolveProviderError::Database(cause) if matches!(cause, sqlx::Error::RowNotFound) => {
            error(request, StatusCode::NOT_FOUND, "not_found")
        }
        ResolveProviderError::Database(cause) => sql_error(request, &cause),
    }
}
