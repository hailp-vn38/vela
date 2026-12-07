use super::*;
use crate::services::crawl::{
    AuthStatus, CrawlFlow, CrawlRunTrigger, CrawlServiceError, FlowOrigin, store::CrawlRunRecord,
};
use serde::Serialize;
use std::sync::Arc;

#[derive(Serialize)]
struct CrawlFlowView {
    flow: CrawlFlow,
    origin: FlowOrigin,
    enabled: bool,
    enabled_at: Option<i64>,
    status: &'static str,
    credential: Value,
    latest_run: Option<CrawlRunRecord>,
}

#[derive(Deserialize)]
struct EnabledInput {
    enabled: bool,
}

#[derive(Deserialize)]
struct CredentialInput {
    credential: crate::database::secrets::SecretValue,
}

#[derive(Deserialize)]
struct RunsQuery {
    limit: Option<u32>,
}

pub(super) fn routes() -> axum::Router<AppState> {
    use axum::routing::{get, post, put};
    axum::Router::new()
        .route("/crawl/flows", get(list_flows).post(create_flow))
        .route(
            "/crawl/flows/{flow_id}",
            get(get_flow).put(update_flow).delete(delete_flow),
        )
        .route("/crawl/flows/{flow_id}/enabled", put(set_enabled))
        .route("/crawl/flows/{flow_id}/credential", put(set_credential))
        .route("/crawl/flows/{flow_id}/cookies", post(import_cookies))
        .route("/crawl/flows/{flow_id}/run", post(run_flow))
        .route("/crawl/flows/{flow_id}/runs", get(list_runs))
}

async fn list_flows(State(state): State<AppState>) -> Response {
    let Some(service) = state.get_or_init_crawl_service() else {
        return service_error(CrawlServiceError::Unavailable);
    };
    let flows = match service.list_flows().await {
        Ok(flows) => flows,
        Err(error) => return service_error(error),
    };
    let latest = match service.latest_runs().await {
        Ok(latest) => latest,
        Err(error) => return service_error(error),
    };
    let mut result = Vec::with_capacity(flows.len());
    for stored in flows {
        let credential = match service.credential(&stored.flow.id).await {
            Ok(record) => crate::database::credentials::metadata(record.as_deref()),
            Err(error) => return service_error(error),
        };
        let auth_status = match service.auth_status_for(&stored.flow).await {
            Ok(status) => status,
            Err(error) => return service_error(error),
        };
        let status = flow_status(stored.enabled, auth_status);
        result.push(CrawlFlowView {
            latest_run: latest.get(&stored.flow.id).cloned(),
            flow: stored.flow,
            origin: stored.origin,
            enabled: stored.enabled,
            enabled_at: stored.enabled_at,
            status,
            credential,
        });
    }
    (StatusCode::OK, Json(result)).into_response()
}

async fn get_flow(Path(flow_id): Path<String>, State(state): State<AppState>) -> Response {
    let Some(service) = state.get_or_init_crawl_service() else {
        return service_error(CrawlServiceError::Unavailable);
    };
    let stored = match service.flow(&flow_id).await {
        Ok(stored) => stored,
        Err(error) => return service_error(error),
    };
    let credential = match service.credential(&flow_id).await {
        Ok(record) => crate::database::credentials::metadata(record.as_deref()),
        Err(error) => return service_error(error),
    };
    let latest_run = match service.latest_runs().await {
        Ok(latest) => latest.get(&flow_id).cloned(),
        Err(error) => return service_error(error),
    };
    let auth_status = match service.auth_status_for(&stored.flow).await {
        Ok(status) => status,
        Err(error) => return service_error(error),
    };
    let status = flow_status(stored.enabled, auth_status);
    (
        StatusCode::OK,
        Json(CrawlFlowView {
            flow: stored.flow,
            origin: stored.origin,
            enabled: stored.enabled,
            enabled_at: stored.enabled_at,
            status,
            credential,
            latest_run,
        }),
    )
        .into_response()
}

fn flow_status(enabled: bool, auth_status: AuthStatus) -> &'static str {
    if !enabled {
        return "disabled";
    }
    match auth_status {
        AuthStatus::NotRequired | AuthStatus::Ready => "ready",
        AuthStatus::NeedsCredential => "needs_credential",
        AuthStatus::NeedsLogin => "needs_login",
        AuthStatus::Unavailable => "unavailable",
    }
}

async fn import_cookies(
    Path(flow_id): Path<String>,
    State(state): State<AppState>,
    request: Request,
) -> Response {
    let Some(service) = state.get_or_init_crawl_service() else {
        return service_error(CrawlServiceError::Unavailable);
    };
    let content_type = request
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("application/json")
        .split(';')
        .next()
        .unwrap_or("application/json")
        .trim();
    if !matches!(
        content_type,
        "application/json" | "text/plain" | "text/x-netscape-cookie"
    ) {
        return (
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            Json(serde_json::json!({"error":"unsupported_cookie_format"})),
        )
            .into_response();
    }
    let body = match to_bytes(request.into_body(), MAX_BODY).await {
        Ok(body) => body,
        Err(_) => {
            return (
                StatusCode::PAYLOAD_TOO_LARGE,
                Json(serde_json::json!({"error":"cookie_import_too_large"})),
            )
                .into_response();
        }
    };
    let document = match std::str::from_utf8(&body) {
        Ok(document) => document,
        Err(_) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({"error":"invalid_cookie_import"})),
            )
                .into_response();
        }
    };
    match service.import_cookies(&flow_id, document).await {
        Ok(()) => (StatusCode::OK, Json(serde_json::json!({"status":"ready"}))).into_response(),
        Err(error) => service_error(error),
    }
}

async fn create_flow(State(state): State<AppState>, request: Request) -> Response {
    let flow = match parse_flow(request).await {
        Ok(flow) => flow,
        Err(response) => return response,
    };
    save_flow(state, flow, StatusCode::CREATED).await
}

async fn update_flow(
    Path(flow_id): Path<String>,
    State(state): State<AppState>,
    request: Request,
) -> Response {
    let flow = match parse_flow(request).await {
        Ok(flow) => flow,
        Err(response) => return response,
    };
    if flow.id != flow_id {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({"error":"flow_id_mismatch"})),
        )
            .into_response();
    }
    save_flow(state, flow, StatusCode::OK).await
}

async fn save_flow(state: AppState, flow: CrawlFlow, success: StatusCode) -> Response {
    if flow.validate().is_err() {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({"error":"invalid_flow"})),
        )
            .into_response();
    }
    let Some(service) = state.get_or_init_crawl_service() else {
        return service_error(CrawlServiceError::Unavailable);
    };
    match service.save_flow(&flow).await {
        Ok(()) => (success, Json(serde_json::json!({"flow":flow}))).into_response(),
        Err(error) => service_error(error),
    }
}

#[allow(clippy::result_large_err)]
async fn parse_flow(request: Request) -> Result<CrawlFlow, Response> {
    let content_type = request
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("application/json")
        .split(';')
        .next()
        .unwrap_or("application/json")
        .trim()
        .to_owned();
    let body = match to_bytes(request.into_body(), MAX_BODY).await {
        Ok(body) => body,
        Err(_) => {
            return Err((
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({"error":"invalid_flow_document"})),
            )
                .into_response());
        }
    };
    let document = match std::str::from_utf8(&body) {
        Ok(document) => document,
        Err(_) => {
            return Err((
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({"error":"invalid_flow_document"})),
            )
                .into_response());
        }
    };
    let parsed = match content_type.as_str() {
        "application/json" | "application/crawl+json" => CrawlFlow::from_json(document),
        "application/toml" | "text/plain" | "text/x-toml" => CrawlFlow::from_toml(document),
        _ => {
            return Err((
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                Json(serde_json::json!({"error":"unsupported_flow_format"})),
            )
                .into_response());
        }
    };
    parsed.map_err(|error| match error {
        crate::services::crawl::CrawlFlowError::Validation(error) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({
                "error":"invalid_flow",
                "field":error.field,
                "reason":error.reason,
            })),
        )
            .into_response(),
        crate::services::crawl::CrawlFlowError::InvalidDocument => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({"error":"invalid_flow_document"})),
        )
            .into_response(),
    })
}

async fn delete_flow(Path(flow_id): Path<String>, State(state): State<AppState>) -> Response {
    let Some(service) = state.get_or_init_crawl_service() else {
        return service_error(CrawlServiceError::Unavailable);
    };
    match service.delete_user(&flow_id).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(error) => service_error(error),
    }
}

async fn set_enabled(
    Path(flow_id): Path<String>,
    State(state): State<AppState>,
    Json(input): Json<EnabledInput>,
) -> Response {
    let Some(service) = state.get_or_init_crawl_service() else {
        return service_error(CrawlServiceError::Unavailable);
    };
    match service.set_enabled(&flow_id, input.enabled).await {
        Ok(()) => (
            StatusCode::OK,
            Json(serde_json::json!({"enabled":input.enabled})),
        )
            .into_response(),
        Err(error) => service_error(error),
    }
}

async fn set_credential(
    Path(flow_id): Path<String>,
    State(state): State<AppState>,
    Json(input): Json<CredentialInput>,
) -> Response {
    if !crate::database::credentials::valid_input(&input.credential) {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({"error":"invalid_credential"})),
        )
            .into_response();
    }
    let Some(service) = state.get_or_init_crawl_service() else {
        return service_error(CrawlServiceError::Unavailable);
    };
    let sealed = match state
        .secret_resolver
        .seal(&input.credential, &format!("crawl_flow:{flow_id}"))
    {
        Ok(sealed) => sealed,
        Err(_) => {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(serde_json::json!({"error":"credential_seal_unavailable"})),
            )
                .into_response();
        }
    };
    if let Err(error) = service.set_credential(&flow_id, &sealed).await {
        return service_error(error);
    }
    let metadata = crate::database::credentials::metadata(Some(&sealed));
    (
        StatusCode::OK,
        Json(serde_json::json!({"credential":metadata})),
    )
        .into_response()
}

async fn run_flow(Path(flow_id): Path<String>, State(state): State<AppState>) -> Response {
    let Some(service) = state.get_or_init_crawl_service() else {
        return service_error(CrawlServiceError::Unavailable);
    };
    let run_id = match service.enqueue(&flow_id, CrawlRunTrigger::Manual).await {
        Ok(run_id) => run_id,
        Err(error) => return service_error(error),
    };
    let worker = Arc::clone(&service);
    let run_id_for_task = run_id.clone();
    tokio::spawn(async move {
        if worker.execute_queued(&run_id_for_task).await.is_err() {
            tracing::warn!(
                event = "crawl_run_execution_failed",
                "Crawl run execution failed"
            );
        }
    });
    (
        StatusCode::ACCEPTED,
        Json(serde_json::json!({"run_id":run_id,"status":"queued"})),
    )
        .into_response()
}

async fn list_runs(
    Path(flow_id): Path<String>,
    Query(query): Query<RunsQuery>,
    State(state): State<AppState>,
) -> Response {
    let Some(service) = state.get_or_init_crawl_service() else {
        return service_error(CrawlServiceError::Unavailable);
    };
    if let Err(error) = service.flow(&flow_id).await {
        return service_error(error);
    }
    match service.runs(&flow_id, query.limit.unwrap_or(50)).await {
        Ok(runs) => (StatusCode::OK, Json(runs)).into_response(),
        Err(error) => service_error(error),
    }
}

fn service_error(error: CrawlServiceError) -> Response {
    let (status, code) = match error {
        CrawlServiceError::NotFound => (StatusCode::NOT_FOUND, "not_found"),
        CrawlServiceError::Disabled | CrawlServiceError::ActiveRun => {
            (StatusCode::CONFLICT, "flow_not_runnable")
        }
        CrawlServiceError::Conflict => (StatusCode::CONFLICT, "flow_conflict"),
        CrawlServiceError::InvalidFlow => (StatusCode::BAD_REQUEST, "invalid_flow"),
        CrawlServiceError::InvalidCookieImport => {
            (StatusCode::BAD_REQUEST, "invalid_cookie_import")
        }
        CrawlServiceError::CookieImportTooLarge => {
            (StatusCode::PAYLOAD_TOO_LARGE, "cookie_import_too_large")
        }
        CrawlServiceError::Storage => (StatusCode::INTERNAL_SERVER_ERROR, "storage_failed"),
        CrawlServiceError::Unavailable => (StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    };
    (status, Json(serde_json::json!({"error":code}))).into_response()
}

#[cfg(test)]
#[path = "crawl_tests.rs"]
mod tests;
