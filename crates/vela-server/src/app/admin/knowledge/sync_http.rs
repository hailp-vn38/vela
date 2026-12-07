use super::*;
use crate::app::wiki_sync::SyncRunError;
use axum::Json;
use serde::Serialize;
use wiki::{DisabledReason, SyncError, SyncReport, SyncStatus};

#[derive(Serialize)]
struct SyncConfigurationView<'a> {
    remote_url: &'a str,
    branch: &'a str,
    auto: bool,
    interval_min: u64,
}

#[derive(Serialize)]
struct SyncView<'a> {
    status: SyncStatus,
    configuration: SyncConfigurationView<'a>,
}

pub(in crate::app::admin) async fn knowledge_sync(
    State(state): State<AppState>,
    req: Request,
) -> Response {
    if open_wiki(&state).await.is_none() {
        return knowledge_unavailable(&req);
    }
    let config = &state.config.wiki.sync;
    let status = if !config.enabled {
        SyncStatus::Disabled {
            reason: DisabledReason::NotConfigured,
        }
    } else {
        state
            .wiki_sync_service
            .get()
            .map(|service| service.status())
            .unwrap_or_else(|| SyncStatus::Error {
                kind: wiki::SyncErrorKind::Git,
                message: "sync_starting".into(),
            })
    };
    Json(SyncView {
        status,
        configuration: SyncConfigurationView {
            remote_url: if config.enabled {
                &config.remote_url
            } else {
                ""
            },
            branch: &config.branch,
            auto: config.enabled,
            interval_min: config.interval_min,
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
    if !state.config.wiki.sync.enabled {
        return error(&req, StatusCode::CONFLICT, "sync_disabled");
    }
    let Some(service) = state.wiki_sync_service.get().cloned() else {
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

fn sync_error(req: &Request, error_value: SyncError) -> Response {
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
