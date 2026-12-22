//! Admin routes for server provider defaults (ADR 0171): the provider each type uses when a
//! Template leaves it unbound or an Agent has no Template. A change applies to new sessions.

use super::{AppState, common};
use crate::{
    database::providers::server_defaults::DEFAULT_TYPES, providers::config_catalog::ProviderRef,
};
use axum::{
    Json, Router,
    extract::{Path, Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use serde::{Deserialize, Serialize};

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/provider-defaults", get(list_defaults))
        .route(
            "/provider-defaults/{provider_type}",
            axum::routing::put(set_default).delete(clear_default),
        )
}

#[derive(Serialize)]
struct DefaultItem {
    #[serde(rename = "type")]
    kind: &'static str,
    /// The stored default as a provider reference, or null when none is stored.
    provider_key: Option<String>,
}

#[derive(Deserialize)]
struct SetDefault {
    provider_key: String,
}

async fn list_defaults(State(state): State<AppState>, request: Request) -> Response {
    let database = match common::database(&state) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let Ok(stored) = database.server_provider_defaults().await else {
        return unavailable(&request);
    };
    let items: Vec<DefaultItem> = DEFAULT_TYPES
        .into_iter()
        .map(|kind| DefaultItem {
            kind,
            provider_key: stored
                .iter()
                .find(|(stored_kind, _)| stored_kind == kind)
                .map(|(_, key)| key.clone()),
        })
        .collect();
    Json(serde_json::json!({ "items": items })).into_response()
}

async fn set_default(
    State(state): State<AppState>,
    Path(provider_type): Path<String>,
    request: Request,
) -> Response {
    if !DEFAULT_TYPES.contains(&provider_type.as_str()) {
        return common::error(&request, StatusCode::NOT_FOUND, "not_found");
    }
    let (request, body) = match common::json::<SetDefault>(request).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let Ok(reference) = ProviderRef::parse(&body.provider_key, Some(&provider_type)) else {
        return common::error(&request, StatusCode::BAD_REQUEST, "invalid_provider");
    };
    let database = match common::database(&state) {
        Ok(value) => value,
        Err(response) => return response,
    };
    match database
        .set_server_provider_default(&provider_type, &reference)
        .await
    {
        Ok(()) => {
            sync_background_agents(&state, &provider_type).await;
            StatusCode::NO_CONTENT.into_response()
        }
        Err(cause) => common::write_error(&request, cause),
    }
}

async fn clear_default(
    State(state): State<AppState>,
    Path(provider_type): Path<String>,
    request: Request,
) -> Response {
    if !DEFAULT_TYPES.contains(&provider_type.as_str()) {
        return common::error(&request, StatusCode::NOT_FOUND, "not_found");
    }
    let database = match common::database(&state) {
        Ok(value) => value,
        Err(response) => return response,
    };
    match database.clear_server_provider_default(&provider_type).await {
        Ok(()) => {
            sync_background_agents(&state, &provider_type).await;
            StatusCode::NO_CONTENT.into_response()
        }
        Err(_) => unavailable(&request),
    }
}

/// Background agents without an LLM of their own run on the default one.
async fn sync_background_agents(state: &AppState, provider_type: &str) {
    if provider_type == "llm"
        && let Err(cause) = crate::services::task_flow::sync_orchestrator(&state.task_flow()).await
    {
        tracing::warn!(error = %cause, "failed to reconfigure orchestrator after a default LLM change");
    }
}

fn unavailable(request: &Request) -> Response {
    common::error(
        request,
        StatusCode::SERVICE_UNAVAILABLE,
        "database_unavailable",
    )
}
