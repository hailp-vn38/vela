//! Admin routes for Model Packages: list, download, cancel and remove local model files
//! (ADR 0171).

use super::{AppState, common};
use crate::services::provider::model_packages::{PackageError, PackageStatus};
use axum::{
    Json, Router,
    extract::{Path, Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::Serialize;

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/models", get(list_models))
        .route("/models/{adapter}", axum::routing::delete(remove_model))
        .route("/models/{adapter}/download", post(download_model))
        .route("/models/{adapter}/cancel", post(cancel_model))
}

#[derive(Serialize)]
struct ModelItem {
    #[serde(flatten)]
    status: PackageStatus,
    /// Providers built on this adapter; the package cannot be removed while any exist.
    used_by: Vec<String>,
}

async fn list_models(State(state): State<AppState>, request: Request) -> Response {
    let mut items = Vec::new();
    for status in state.model_packages.list() {
        let Ok(used_by) = used_by(&state, status.adapter).await else {
            return unavailable(&request);
        };
        items.push(ModelItem { status, used_by });
    }
    Json(serde_json::json!({ "items": items })).into_response()
}

async fn download_model(
    State(state): State<AppState>,
    Path(adapter): Path<String>,
    request: Request,
) -> Response {
    respond(&request, state.model_packages.start(&adapter))
}

async fn cancel_model(
    State(state): State<AppState>,
    Path(adapter): Path<String>,
    request: Request,
) -> Response {
    respond(&request, state.model_packages.cancel(&adapter))
}

async fn remove_model(
    State(state): State<AppState>,
    Path(adapter): Path<String>,
    request: Request,
) -> Response {
    if state.model_packages.installed(&adapter).is_none() {
        return common::error(&request, StatusCode::NOT_FOUND, "not_found");
    }
    match used_by(&state, &adapter).await {
        Ok(keys) if !keys.is_empty() => {
            return common::error(&request, StatusCode::CONFLICT, "model_in_use");
        }
        Ok(_) => {}
        Err(()) => return unavailable(&request),
    }
    respond(&request, state.model_packages.remove(&adapter))
}

fn respond(request: &Request, result: Result<PackageStatus, PackageError>) -> Response {
    match result {
        Ok(status) => Json(status).into_response(),
        Err(PackageError::NotFound) => common::error(request, StatusCode::NOT_FOUND, "not_found"),
        Err(PackageError::Busy) => {
            common::error(request, StatusCode::CONFLICT, "model_downloading")
        }
        Err(PackageError::Disk) => common::error(
            request,
            StatusCode::INTERNAL_SERVER_ERROR,
            "model_remove_failed",
        ),
    }
}

/// Database providers and file-configured instances built on `adapter`.
async fn used_by(state: &AppState, adapter: &str) -> Result<Vec<String>, ()> {
    let database = state.database.as_ref().ok_or(())?;
    let mut keys = database
        .provider_keys_using_adapter(adapter)
        .await
        .map_err(|_| ())?;
    let providers = &state.config.providers;
    let mut configured = |kind: &str, instances: Vec<(&String, &'static str)>| {
        keys.extend(
            instances
                .into_iter()
                .filter(|(_, instance_adapter)| *instance_adapter == adapter)
                .map(|(key, _)| format!("config:{kind}:{key}")),
        );
    };
    configured(
        "vad",
        providers
            .vad
            .instances
            .iter()
            .map(|(k, i)| (k, i.adapter()))
            .collect(),
    );
    configured(
        "asr",
        providers
            .asr
            .instances
            .iter()
            .map(|(k, i)| (k, i.adapter()))
            .collect(),
    );
    configured(
        "tts",
        providers
            .tts
            .instances
            .iter()
            .map(|(k, i)| (k, i.adapter()))
            .collect(),
    );
    configured(
        "speaker",
        providers
            .speaker
            .instances
            .iter()
            .map(|(k, i)| (k, i.adapter()))
            .collect(),
    );
    Ok(keys)
}

fn unavailable(request: &Request) -> Response {
    common::error(
        request,
        StatusCode::SERVICE_UNAVAILABLE,
        "database_unavailable",
    )
}
