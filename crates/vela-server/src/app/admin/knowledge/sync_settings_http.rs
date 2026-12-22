//! Sync settings the admin web edits: remote, schedule, deploy key and a connection test.

use super::sync_http::sync_error;
use super::*;
use crate::app::wiki_sync::{
    ApplyError, DeployKeyError, SettingsError, WebSyncSettings, apply_web_settings, test_remote,
};
use axum::Json;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SyncSettingsBody {
    remote_url: String,
    branch: String,
    auto: bool,
    interval_min: u64,
}

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct DeployKeyBody {
    rotate: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TestBody {
    remote_url: String,
    branch: String,
}

pub(in crate::app::admin) async fn knowledge_sync_configure(
    State(state): State<AppState>,
    req: Request,
) -> Response {
    let (req, body): (_, SyncSettingsBody) = match json(req).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let input = WebSyncSettings {
        enabled: body.auto,
        remote_url: body.remote_url.trim().to_string(),
        branch: body.branch.trim().to_string(),
        interval_min: body.interval_min,
    };
    match apply_web_settings(&state, input).await {
        Ok(status) => Json(serde_json::json!({ "status": status })).into_response(),
        Err(error_value) => apply_error(&req, error_value),
    }
}

pub(in crate::app::admin) async fn knowledge_sync_disable(
    State(state): State<AppState>,
    req: Request,
) -> Response {
    if state.knowledge.sync.managed_by_config() {
        return apply_error(&req, ApplyError::ManagedByConfig);
    }
    let Some(mut input) = state.knowledge.sync.saved() else {
        return StatusCode::NO_CONTENT.into_response();
    };
    input.enabled = false;
    match apply_web_settings(&state, input).await {
        Ok(_) => StatusCode::NO_CONTENT.into_response(),
        Err(error_value) => apply_error(&req, error_value),
    }
}

pub(in crate::app::admin) async fn knowledge_sync_deploy_key(
    State(state): State<AppState>,
    req: Request,
) -> Response {
    let (req, body): (_, DeployKeyBody) = match json(req).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    if state.knowledge.sync.managed_by_config() {
        return apply_error(&req, ApplyError::ManagedByConfig);
    }
    let _changing = state.knowledge.sync.changing.lock().await;
    let key = state.knowledge.sync.deploy_key();
    let generated = tokio::task::spawn_blocking(move || key.generate(body.rotate)).await;
    match generated {
        Ok(Ok(public)) => Json(public).into_response(),
        Ok(Err(DeployKeyError::Exists)) => error(&req, StatusCode::CONFLICT, "deploy_key_exists"),
        Ok(Err(DeployKeyError::KeygenMissing)) => {
            error(&req, StatusCode::SERVICE_UNAVAILABLE, "ssh_keygen_missing")
        }
        Ok(Err(DeployKeyError::Io(message))) => {
            tracing::error!(%message, "Wiki sync deploy key generation failed");
            deploy_key_failed(&req, &message)
        }
        Err(join) => {
            tracing::error!(error = %join, "Wiki sync deploy key task failed");
            deploy_key_failed(&req, &join.to_string())
        }
    }
}

/// `deploy_key_failed` with the cause, so the admin sees it without reading server logs.
fn deploy_key_failed(req: &Request, message: &str) -> Response {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(serde_json::json!({"error":{
            "code": "deploy_key_failed",
            "message": message,
            "request_id": id(req),
        }})),
    )
        .into_response()
}

pub(in crate::app::admin) async fn knowledge_sync_test(
    State(state): State<AppState>,
    req: Request,
) -> Response {
    let (req, body): (_, TestBody) = match json(req).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let (remote_url, branch) = (body.remote_url.trim().into(), body.branch.trim().into());
    match test_remote(&state, remote_url, branch).await {
        Ok(branch_exists) => {
            Json(serde_json::json!({ "branch_exists": branch_exists })).into_response()
        }
        Err(error_value) => apply_error(&req, error_value),
    }
}

fn apply_error(req: &Request, error_value: ApplyError) -> Response {
    let (status, code) = match error_value {
        ApplyError::Sync(sync) => return sync_error(req, sync),
        ApplyError::ManagedByConfig => (StatusCode::CONFLICT, "sync_managed_by_config"),
        ApplyError::InProgress => (StatusCode::CONFLICT, "sync_in_progress"),
        ApplyError::UnrelatedHistory => (StatusCode::CONFLICT, "sync_unrelated_history"),
        ApplyError::Settings(SettingsError::UnsupportedRemote) => {
            (StatusCode::BAD_REQUEST, "sync_unsupported_remote")
        }
        ApplyError::Settings(SettingsError::DeployKeyMissing) => {
            (StatusCode::BAD_REQUEST, "sync_deploy_key_missing")
        }
        ApplyError::Settings(SettingsError::Invalid) => {
            (StatusCode::BAD_REQUEST, "validation_failed")
        }
        ApplyError::Unavailable => (StatusCode::SERVICE_UNAVAILABLE, "knowledge_unavailable"),
        ApplyError::Storage => (
            StatusCode::INTERNAL_SERVER_ERROR,
            "sync_settings_write_failed",
        ),
    };
    error(req, status, code)
}
