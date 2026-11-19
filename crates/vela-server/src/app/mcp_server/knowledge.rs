//! Streamable HTTP MCP transport and Bearer / API-Key authentication for Knowledge (`WikiEngine`).

use super::AppState;
use crate::tools::host::HostContext;
use axum::{
    Router,
    extract::{Request, State},
    http::{HeaderMap, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
};
use rmcp::transport::streamable_http_server::{
    StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager,
};
use std::{sync::Arc, time::Duration};

fn extract_credential(headers: &HeaderMap) -> Option<&str> {
    if let Some(auth_val) = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
    {
        let trimmed = auth_val.trim();
        if let Some(rest) = trimmed
            .strip_prefix("Bearer ")
            .or_else(|| trimmed.strip_prefix("bearer "))
        {
            let token = rest.trim();
            if !token.is_empty() {
                return Some(token);
            }
        }
    }
    headers
        .get("x-api-key")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

#[derive(Clone)]
struct KnowledgeAuthState {
    state: AppState,
}

pub(super) fn router(state: &AppState) -> Router<AppState> {
    let mcp_cfg = &state.config.wiki.mcp;
    // rmcp only accepts loopback Host headers by default, which blocks every client reaching
    // the server over LAN/Tailscale. `authenticate` requires a valid bearer token before rmcp
    // sees the request, and a DNS-rebinding page cannot present that token.
    let config = StreamableHttpServerConfig::default()
        .with_legacy_session_mode(false)
        .with_json_response(true)
        .with_max_request_body_bytes(256 * 1024)
        .with_cancellation_token(state.lifecycle.stopping().clone())
        .disable_allowed_hosts();

    let adapter_state = state.clone();
    let service = StreamableHttpService::new(
        move || {
            let core = adapter_state
                .knowledge_mcp
                .get()
                .map(|handles| Arc::clone(&handles.mcp))
                .expect("knowledge MCP middleware admits only an initialized host");
            Ok(super::endpoint::McpEndpoint::new(core))
        },
        Arc::new(LocalSessionManager::default()),
        config,
    );

    let path = mcp_cfg.path.trim();
    let route_path = if path.is_empty() {
        "/mcp/knowledge"
    } else {
        path
    };

    Router::new()
        .route_service(route_path, service)
        .route_layer(middleware::from_fn_with_state(
            KnowledgeAuthState {
                state: state.clone(),
            },
            authenticate,
        ))
}

async fn authenticate(
    State(auth): State<KnowledgeAuthState>,
    mut request: Request,
    next: Next,
) -> Response {
    if !auth.state.admission_gate().is_open() {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    let Some(handles) = auth.state.knowledge_mcp.get() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let core = &handles.mcp;
    if !core.is_enabled() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Some(_permit) = core.try_acquire_permit() else {
        return StatusCode::TOO_MANY_REQUESTS.into_response();
    };
    let ctx = extract_credential(request.headers()).and_then(|token| core.verify_token(token));
    let Some(ctx) = ctx else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let request_timeout = ctx
        .deadline
        .saturating_duration_since(tokio::time::Instant::now())
        + Duration::from_secs(5);
    request
        .extensions_mut()
        .insert(HostContext::from_knowledge(ctx));
    match tokio::time::timeout(request_timeout, next.run(request)).await {
        Ok(response) => response,
        Err(_) => StatusCode::GATEWAY_TIMEOUT.into_response(),
    }
}
