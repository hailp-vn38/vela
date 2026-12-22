use super::*;
use crate::app::wiki_sync::SyncRunError;
use axum::Json;
use serde::Serialize;
use wiki::{DisabledReason, SyncError, SyncReport, SyncStatus};

#[derive(Serialize)]
struct SyncConfigurationView {
    remote_url: String,
    branch: String,
    auto: bool,
    interval_min: u64,
    /// `[wiki.sync]` in TOML enables sync; the web shows it read-only.
    managed_by_config: bool,
}

#[derive(Serialize)]
struct SyncView {
    status: SyncStatus,
    configuration: SyncConfigurationView,
    /// The public half of the generated key, for web-managed sync only.
    deploy_key: Option<crate::app::wiki_sync::PublicKey>,
}

pub(in crate::app::admin) async fn knowledge_sync(
    State(state): State<AppState>,
    req: Request,
) -> Response {
    if open_wiki(&state).await.is_none() {
        return knowledge_unavailable(&req);
    }
    let control = &state.knowledge.sync;
    let config = control.effective();
    let managed_by_config = control.managed_by_config();
    let shows_remote = if managed_by_config {
        config.enabled
    } else {
        control.saved().is_some()
    };
    let status = if !config.enabled {
        SyncStatus::Disabled {
            reason: DisabledReason::NotConfigured,
        }
    } else {
        state
            .knowledge
            .sync_service
            .get()
            .map(|service| service.status())
            .unwrap_or_else(|| SyncStatus::Error {
                kind: wiki::SyncErrorKind::Git,
                message: "sync_starting".into(),
            })
    };
    Json(SyncView {
        status,
        deploy_key: (!managed_by_config)
            .then(|| control.deploy_key().public())
            .flatten(),
        configuration: SyncConfigurationView {
            remote_url: if shows_remote {
                config.remote_url
            } else {
                String::new()
            },
            branch: config.branch,
            auto: config.enabled,
            interval_min: config.interval_min,
            managed_by_config,
        },
    })
    .into_response()
}

pub(in crate::app::admin) async fn knowledge_sync_now(
    State(state): State<AppState>,
    req: Request,
) -> Response {
    if open_wiki(&state).await.is_none() {
        return knowledge_unavailable(&req);
    }
    if !state.knowledge.sync.effective().enabled {
        return error(&req, StatusCode::CONFLICT, "sync_disabled");
    }
    let Some(service) = state.knowledge.sync_service.get().cloned() else {
        return error(&req, StatusCode::SERVICE_UNAVAILABLE, "sync_unavailable");
    };
    if service.is_sync_in_progress() {
        return error(&req, StatusCode::CONFLICT, "sync_in_progress");
    }
    match service.sync_now_detached().await {
        Ok(report) => Json::<SyncReport>(report).into_response(),
        Err(SyncRunError::InProgress) => error(&req, StatusCode::CONFLICT, "sync_in_progress"),
        Err(SyncRunError::ShuttingDown) => {
            error(&req, StatusCode::SERVICE_UNAVAILABLE, "sync_unavailable")
        }
        Err(SyncRunError::Sync(error_value)) => sync_error(&req, error_value),
    }
}

pub(super) fn sync_error(req: &Request, error_value: SyncError) -> Response {
    let code = match error_value.kind() {
        wiki::SyncErrorKind::GitMissing => "sync_no_git",
        wiki::SyncErrorKind::ReadOnly => "sync_read_only",
        wiki::SyncErrorKind::Auth => "sync_auth",
        wiki::SyncErrorKind::Network => "sync_network",
        wiki::SyncErrorKind::Timeout => "sync_timeout",
        wiki::SyncErrorKind::FileTooLarge => "sync_file_too_large",
        wiki::SyncErrorKind::UnsafeRemote => "sync_unsafe_remote",
        wiki::SyncErrorKind::Vault => "sync_vault",
        wiki::SyncErrorKind::Git => "sync_git",
    };
    let status = match error_value.kind() {
        wiki::SyncErrorKind::Auth | wiki::SyncErrorKind::UnsafeRemote => StatusCode::BAD_GATEWAY,
        wiki::SyncErrorKind::Network | wiki::SyncErrorKind::Timeout => {
            StatusCode::SERVICE_UNAVAILABLE
        }
        wiki::SyncErrorKind::ReadOnly => StatusCode::CONFLICT,
        _ => StatusCode::BAD_REQUEST,
    };
    error(req, status, code)
}
