//! Admin routes for System settings (ADR 0173).

use super::{AppState, common, id};
use crate::{
    config::system_settings::Section,
    database::secrets::SecretValue,
    services::system::settings::{NewPasswords, SaveContext, SaveError},
};
use axum::{
    Json, Router,
    extract::{Path, Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post, put},
};
use serde::Deserialize;
use serde_json::Value;

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/system/settings", get(show))
        .route("/system/settings/{section}", put(save))
        .route("/system/restart", post(restart))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SaveSection {
    /// Every field of the section.
    values: Value,
    /// Device Push only; an absent password keeps the stored one.
    #[serde(default)]
    broker_password: Option<SecretValue>,
    #[serde(default)]
    client_password: Option<SecretValue>,
}

/// Answers first; the ordered shutdown lets this response finish.
async fn restart(State(state): State<AppState>, request: Request) -> StatusCode {
    tracing::info!(
        subsystem = "system",
        event = "server_restart_requested",
        request_id = id(&request),
        "An Admin asked the server to restart"
    );
    state.lifecycle.restart().cancel();
    StatusCode::ACCEPTED
}

async fn show(State(state): State<AppState>, request: Request) -> Response {
    let database = match common::database(&state) {
        Ok(value) => value,
        Err(response) => return response,
    };
    match database.system_settings().await {
        Ok(stored) => Json(state.system.settings.view(&state.config, &stored)).into_response(),
        Err(_) => common::error(
            &request,
            StatusCode::SERVICE_UNAVAILABLE,
            "database_unavailable",
        ),
    }
}

async fn save(
    State(state): State<AppState>,
    Path(section): Path<String>,
    request: Request,
) -> Response {
    let Some(section) = Section::parse(&section) else {
        return common::error(&request, StatusCode::NOT_FOUND, "not_found");
    };
    let expected = match common::expected(request.headers()) {
        Ok(value) => value,
        Err(code) => return common::error(&request, StatusCode::BAD_REQUEST, code),
    };
    let (request, body) = match common::json::<SaveSection>(request).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    if section != Section::DevicePush
        && (body.broker_password.is_some() || body.client_password.is_some())
    {
        return common::error(&request, StatusCode::BAD_REQUEST, "validation_failed");
    }
    let passwords = NewPasswords {
        broker: body.broker_password,
        client: body.client_password,
    };
    match state
        .system
        .settings
        .save(
            SaveContext {
                config: &state.config,
                database: state.database.as_deref(),
                secret_resolver: state.secret_resolver.as_ref(),
                enrollment_runtime: &state.devices.enrollment_runtime,
            },
            section,
            body.values,
            passwords,
            expected,
            id(&request),
        )
        .await
    {
        Ok(stored) => Json(state.system.settings.view(&state.config, &stored)).into_response(),
        Err(SaveError::Write(cause)) => common::write_error(&request, cause),
        Err(SaveError::Invalid(reason)) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({"error": {
                "code": "settings_invalid",
                "message": reason,
                "request_id": id(&request),
            }})),
        )
            .into_response(),
    }
}
