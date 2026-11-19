//! Authentication and MCP envelopes only; tool authority and dispatch belong to SystemMcp / KnowledgeMcp.
mod auth;
mod endpoint;
mod knowledge;
use super::AppState;
use crate::tools::{host::HostContext, system_mcp::SystemCaller};
use axum::{
    Router,
    extract::{Request, State},
    http::{StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
};
use rmcp::transport::streamable_http_server::{
    StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager,
};
use std::sync::Arc;

pub(crate) fn validate(
    config: &crate::config::AppConfig,
) -> Result<(), crate::config::ConfigError> {
    if config.system_mcp.http.enabled && auth::Verifier::new(config).is_err() {
        return Err(crate::config::ConfigError::Validation("System MCP HTTP requires dedicated JWT settings, HTTPS resource/origins, and loopback bind".into()));
    }
    Ok(())
}
#[derive(Clone)]
struct AuthState {
    state: AppState,
    verifier: Arc<auth::Verifier>,
    permits: Arc<tokio::sync::Semaphore>,
}
pub(super) fn router(state: &AppState) -> Router<AppState> {
    let sys = if state.config.system_mcp.http.enabled
        && let Ok(verifier) = auth::Verifier::new(&state.config)
    {
        authenticated_router(state, verifier)
    } else {
        Router::new()
    };
    sys.merge(knowledge::router(state))
}
fn authenticated_router(state: &AppState, verifier: auth::Verifier) -> Router<AppState> {
    let Some(core) = &state.system_mcp else {
        return Router::new();
    };
    let core = core.clone();
    let mut config = StreamableHttpServerConfig::default()
        .with_legacy_session_mode(false)
        .with_json_response(true)
        .with_max_request_body_bytes(16 * 1024)
        .with_cancellation_token(state.lifecycle.stopping().clone())
        .enforce_origin_validation();
    let resource =
        url::Url::parse(&state.config.system_mcp.http.audience).expect("validated resource");
    config.allowed_hosts =
        vec![resource[url::Position::BeforeHost..url::Position::AfterPort].to_owned()];
    config.allowed_origins = state.config.system_mcp.http.allowed_origins.clone();
    let service = StreamableHttpService::new(
        move || Ok(endpoint::McpEndpoint::new(core.clone())),
        Arc::new(LocalSessionManager::default()),
        config,
    );
    Router::new()
        .route_service("/mcp/system", service)
        .route_layer(middleware::from_fn_with_state(
            AuthState {
                state: state.clone(),
                verifier: Arc::new(verifier),
                permits: Arc::new(tokio::sync::Semaphore::new(16)),
            },
            authenticate,
        ))
}
async fn authenticate(State(auth): State<AuthState>, mut request: Request, next: Next) -> Response {
    if !auth.state.admission_gate().is_open() {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    let Ok(_permit) = auth.permits.clone().try_acquire_owned() else {
        return StatusCode::TOO_MANY_REQUESTS.into_response();
    };
    let ctx = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .and_then(|v| auth.verifier.verify(v).ok());
    let Some(ctx) = ctx else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let Some(db) = &auth.state.database else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let SystemCaller::Remote {
        jti, expires_at, ..
    } = &ctx.caller
    else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    if !db
        .system_mcp_token_allowed(jti, *expires_at)
        .await
        .unwrap_or(false)
    {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    request
        .extensions_mut()
        .insert(HostContext::from_system(ctx));
    match tokio::time::timeout(std::time::Duration::from_secs(35), next.run(request)).await {
        Ok(response) => response,
        Err(_) => StatusCode::GATEWAY_TIMEOUT.into_response(),
    }
}
#[cfg(test)]
mod tests;
