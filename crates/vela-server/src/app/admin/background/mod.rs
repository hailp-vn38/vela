mod artifacts;
mod attachments;
mod jobs;
mod settings;
mod skills;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_default_llm;
#[cfg(test)]
mod tests_gateway_providers;
#[cfg(test)]
mod tests_recipe;
#[cfg(test)]
mod tests_task_flow;

pub(super) use artifacts::{artifact, list_artifacts};
pub(super) use jobs::{
    batch_delete, cancel, create, delete, events, followup, get, history, list, recipes,
    resolve_invocation, resume, retry, stream,
};
pub(super) use settings::{create_agent, delete_agent, save_settings, settings};
pub(super) use skills::{delete_skill, get_skill, save_skill};

use super::*;
use orchestrator::{ErrorCode, Orchestrator, OrchestratorError};
use std::sync::Arc;

#[allow(clippy::result_large_err)]
fn require_orchestrator(state: &AppState, req: &Request) -> Result<Arc<Orchestrator>, Response> {
    state
        .orchestrator
        .as_ref()
        .cloned()
        .ok_or_else(|| error(req, StatusCode::SERVICE_UNAVAILABLE, "runtime_unavailable"))
}

#[allow(clippy::result_large_err)]
fn orchestrator_for_submit(state: &AppState, req: &Request) -> Result<Arc<Orchestrator>, Response> {
    let disabled = state
        .admin_task_control
        .lock()
        .expect("admin_task_control mutex poisoned")
        .background_enabled_override
        == Some(false);
    if disabled {
        return Err(error(
            req,
            StatusCode::SERVICE_UNAVAILABLE,
            "runtime_unavailable",
        ));
    }
    require_orchestrator(state, req)
}

fn task_failure(request: &Request, cause: OrchestratorError) -> Response {
    if let Some((path, message)) = crate::services::task_flow::recipe_validation_error(&cause) {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({"error":{"code":"invalid_arguments","validation_path":path,"message":message,"request_id":id(request)}})),
        ).into_response();
    }
    let msg = cause.to_string();
    if msg.contains("WORKSPACE_QUOTA_EXCEEDED") {
        return error(
            request,
            StatusCode::INSUFFICIENT_STORAGE,
            "workspace_quota_exceeded",
        );
    }
    if msg.contains("ARTIFACT_TOO_LARGE") {
        return error(request, StatusCode::PAYLOAD_TOO_LARGE, "artifact_too_large");
    }
    let status = match cause.code() {
        ErrorCode::InvalidInput => StatusCode::BAD_REQUEST,
        ErrorCode::NotFound => StatusCode::NOT_FOUND,
        ErrorCode::PermissionDenied => StatusCode::FORBIDDEN,
        ErrorCode::StoreAlreadyOwned
        | ErrorCode::SessionBusy
        | ErrorCode::SessionArchived
        | ErrorCode::RecoveryBlocked
        | ErrorCode::ProviderConfigChanged => StatusCode::CONFLICT,
        _ => StatusCode::SERVICE_UNAVAILABLE,
    };
    error(request, status, cause.code().as_str())
}
