use crate::{
    audio::VadSegmenterConfig,
    config::AppConfig,
    protocol::{ClientMessage, ServerHello, parse_client_message},
    session::{
        ActiveTurnLimiter, OutboundMessage, SessionActor, SessionEvent, SessionRuntimes,
        SpeakerObserve, WriterEvent, WriterTurnOutcome,
    },
    workers::{AsrWorkerRuntime, LlmRuntime, TtsWorkerRuntime, VadWorkerRuntime},
};
use axum::{
    Router,
    extract::{
        Query, State,
        ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade},
    },
    http::{HeaderMap, Request, StatusCode, header},
    middleware,
    response::{IntoResponse, Response},
    routing::get,
};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use std::{sync::Arc, time::Duration};
use tokio::{sync::mpsc, time::timeout};
use tokio_util::sync::CancellationToken;
use tower_http::trace::TraceLayer;
use tracing::{debug, info, warn};
use uuid::Uuid;

pub(crate) mod admin;
mod assistant;
#[cfg(test)]
mod device_presence_ingest_tests;
mod enrollment;
mod inference_api;
mod knowledge_write_gate;
pub(crate) mod mcp_server;
#[cfg(test)]
mod provider_model_preparation_tests;
mod startup;
mod state;
mod transport;
mod wiki_sync;

#[cfg(test)]
#[path = "../../tests/support/admin_auth.rs"]
pub(crate) mod admin_web_token;

pub(crate) use knowledge_write_gate::{KnowledgeWriteGate, gate_knowledge_writes};
pub use startup::{
    BootstrapError, ProviderStartupFailure, Startup, bootstrap_with_providers, start_background,
    startup_providers,
};
#[cfg(test)]
use startup::{ensure_declared_assets_with, prepare_device_push};
pub(crate) use state::GatewayRuntimeDependencies;
pub use state::{AppState, SessionProfileAdmissionError};
#[cfg(test)]
pub(crate) use wiki_sync::WikiSyncService;

/// Recovery command: returns the Admin Password to the public default. See `admin::auth`.
pub async fn reset_admin_password(config: &crate::config::DatabaseConfig) -> anyhow::Result<()> {
    admin::auth::reset_to_default(config).await
}

/// Router over an `AppState`.
///
/// Wires the state's derived services (System MCP, wiki engine, Knowledge MCP) but starts no
/// task: building a router has no side effects beyond that wiring. Production startup calls
/// [`start_background`] separately; a test that needs a scheduler running calls it too.
pub fn router_with_state(mut state: AppState) -> Router {
    wire_services(&mut state);
    router_with_wired_state(state)
}

/// Derived services the routes read from `AppState`. Idempotent: each is built only when absent
/// (the System MCP is rebuilt, which is cheap and holds no task).
pub(crate) fn wire_services(state: &mut AppState) {
    state.system_mcp = Some(Arc::new(
        crate::tools::system_mcp::SystemMcp::new(
            state.config.system_mcp.enabled,
            state.system_status(),
            state.system_metrics.clone(),
            state.config.llm.max_tool_result_chars,
        )
        .with_system_logs(state.system_logs.clone())
        .with_discovery(state.external_mcp.clone(), state.secret_resolver.clone())
        .with_notification_hub(state.notification_hub.clone()),
    ));
    if state.wiki_engine.is_none()
        && (state.config.wiki.enabled
            || state.config.wiki.sync.enabled
            || state.config.wiki.mcp.enabled
            || crate::tools::knowledge_mcp::persisted_settings_exist(
                &state.config.orchestrator.store_dir,
            ))
        && let Ok(engine) = crate::services::task_flow::open_wiki_engine(&state.config.wiki)
    {
        state.wiki_engine = Some(engine);
    }
    if (state.config.wiki.enabled || state.config.wiki.sync.enabled)
        && let Some(engine) = state.wiki_engine.as_deref()
    {
        let _ = state.get_or_init_wiki_vault(engine);
    }
    if state.wiki_engine.is_some() {
        let _ = state.get_or_init_knowledge_mcp();
    }
}

fn router_with_wired_state(state: AppState) -> Router {
    let ota = || {
        get(enrollment::ota::handler)
            .post(enrollment::ota::handler)
            .options(enrollment::ota::options)
            .layer(middleware::from_fn(enrollment::ota::cors_response))
    };
    let activate = || {
        axum::routing::post(enrollment::ota::activate)
            .options(enrollment::ota::options)
            .layer(middleware::from_fn(enrollment::ota::cors_response))
    };
    // OTA routes are always mounted; the handlers own the enrollment policy (a registered Device
    // is served with enrollment off, activation answers 404), so both path spellings agree.
    let router = Router::new()
        .route("/health", get(health))
        .route("/ready", get(ready))
        .route_layer(transport::cors::layer())
        .route("/voice/ota", ota())
        .route("/voice/ota/", ota())
        .route("/voice/ota/activate", activate())
        .route("/voice/ota/activate/", activate())
        .route(
            "/voice/v1/",
            get(transport::websocket::handler).layer(transport::cors::layer()),
        );
    let router = if state.config.vision.enabled {
        let vision_config = &state.config.vision;
        router.route(
            "/mcp/vision/explain",
            get(transport::vision::get_handler)
                .post(transport::vision::post_handler)
                .options(transport::vision::options_handler)
                .layer(transport::vision::body_limit(
                    vision_config.max_image_bytes,
                    vision_config.max_question_bytes,
                ))
                .layer(middleware::map_response(transport::vision::cors_response)),
        )
    } else {
        router
    };
    let router = if state.config.api.enabled {
        router.nest(
            "/api/admin",
            admin::router(state.clone()).layer(transport::cors::layer()),
        )
    } else {
        router
    };
    let router = if state.config.api.enabled && state.config.api.inference_api_enabled {
        router.nest("/v1", inference_api::router(state.clone()))
    } else {
        router
    };
    router
        .merge(mcp_server::router(&state))
        .with_state(state)
        // Never include query parameters here: browser compatibility may carry an auth token.
        .layer(
            TraceLayer::new_for_http()
                .on_request(())
                .on_response(())
                .make_span_with(|request: &Request<_>| {
                    tracing::debug_span!(
                        "http_request",
                        request_id = tracing::field::Empty,
                        method = %request.method(),
                        path = request.uri().path()
                    )
                }),
        )
}

/// Liveness.  It answers exactly one question — is this process running — and deliberately
/// depends on nothing else.
///
/// A database that has gone away, an External MCP server that is refusing connections, or a
/// shutdown that has begun must not make this route fail: doing so would tell an orchestrator to
/// kill a process that is still serving the Voice Sessions it already admitted, and those sessions
/// hold the only copy of their Dialogue History.
async fn health() -> &'static str {
    "ok"
}

/// Readiness.  It answers whether this process can accept a *new* connection, and reports only the
/// application-owned dependencies that decide that.
///
/// The route is deliberately thin: it delegates to [`AppState::readiness`] and returns the bounded
/// class it produced.  There is no admission, no Device lookup, no External MCP discovery and no
/// provider or secret reload on this path — see that method for why each of those belongs to a
/// session instead of to a probe.
async fn ready(State(state): State<AppState>) -> Response {
    let readiness = state.readiness().await;
    if !readiness.is_ready() {
        warn!(
            event = "readiness_degraded",
            reason = readiness.as_str(),
            "The process is running but cannot accept a new Voice connection"
        );
        return (StatusCode::SERVICE_UNAVAILABLE, readiness.as_str()).into_response();
    }
    (StatusCode::OK, "ready").into_response()
}
