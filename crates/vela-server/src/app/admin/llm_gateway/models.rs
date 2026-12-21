//! CRUD of `llm_gateway_models`, the models the gateway serves. Rows are addressed by id.

use super::{gateway_error, *};
use ::llm_gateway::{GatewayError, GatewayModelRequest, GatewayModelView, GatewayModels};

fn models(state: &AppState) -> GatewayModels {
    GatewayModels::new(
        state
            .database
            .as_deref()
            .map(|database| database.pool().clone()),
    )
}

/// Keys of the templates that bind this model ref. A bound model cannot be deleted.
async fn bound_templates(state: &AppState, model_ref: &str) -> Result<Vec<String>, GatewayError> {
    let Some(database) = state.database.as_deref() else {
        return Err(GatewayError::DatabaseUnavailable);
    };
    sqlx::query_scalar(
        "SELECT t.key \
         FROM template_provider_bindings b \
         JOIN agent_templates t ON t.id = b.template_id \
         WHERE b.provider_source = 'gateway' AND b.config_provider_key = ? \
         ORDER BY t.key ASC",
    )
    .bind(model_ref)
    .fetch_all(database.pool())
    .await
    .map_err(|_| GatewayError::DatabaseUnavailable)
}

/// Whether this model, with or without a pinned account, is the server default for `llm`
/// (ADR 0171); such a model cannot be deleted.
async fn is_server_default(state: &AppState, model_ref: &str) -> Result<bool, GatewayError> {
    let Some(database) = state.database.as_deref() else {
        return Err(GatewayError::DatabaseUnavailable);
    };
    sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM server_provider_defaults \
         WHERE provider_source = 'gateway' \
         AND (config_provider_key = ?1 OR substr(config_provider_key, 1, length(?1) + 1) = ?1 || '@'))",
    )
    .bind(model_ref)
    .fetch_one(database.pool())
    .await
    .map_err(|_| GatewayError::DatabaseUnavailable)
}

/// Aliases that point at this model ref. An aliased model cannot be deleted: the alias row would
/// go with it.
async fn aliases_of(state: &AppState, model_ref: &str) -> Result<Vec<String>, GatewayError> {
    let Some(database) = state.database.as_deref() else {
        return Err(GatewayError::DatabaseUnavailable);
    };
    sqlx::query_scalar("SELECT alias FROM inference_api_aliases WHERE model_ref = ? ORDER BY alias")
        .bind(model_ref)
        .fetch_all(database.pool())
        .await
        .map_err(|_| GatewayError::DatabaseUnavailable)
}

pub(in crate::app::admin) async fn list_models(
    State(state): State<AppState>,
    request: Request,
) -> Response {
    match models(&state).list().await {
        Ok(rows) => {
            let models: Vec<GatewayModelView> = rows.iter().map(GatewayModelView::from).collect();
            Json(serde_json::json!({ "models": models })).into_response()
        }
        Err(err) => gateway_error(&request, err),
    }
}

pub(in crate::app::admin) async fn create_model(
    State(state): State<AppState>,
    request: Request,
) -> Response {
    let (request, body): (_, GatewayModelRequest) = match json(request).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let settings = match body.into_settings() {
        Ok(settings) => settings,
        Err(err) => return gateway_error(&request, err),
    };
    match models(&state).create(settings).await {
        Ok(model) => {
            let _ = crate::services::task_flow::sync_orchestrator_from_state(&state).await;
            (
                StatusCode::CREATED,
                Json(serde_json::json!({ "model": GatewayModelView::from(&model) })),
            )
                .into_response()
        }
        Err(err) => gateway_error(&request, err),
    }
}

pub(in crate::app::admin) async fn replace_model(
    State(state): State<AppState>,
    Path(row_id): Path<i64>,
    request: Request,
) -> Response {
    let (request, body): (_, GatewayModelRequest) = match json(request).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let settings = match body.into_settings() {
        Ok(settings) => settings,
        Err(err) => return gateway_error(&request, err),
    };
    match models(&state).update(row_id, settings).await {
        Ok(model) => {
            let _ = crate::services::task_flow::sync_orchestrator_from_state(&state).await;
            Json(serde_json::json!({ "model": GatewayModelView::from(&model) })).into_response()
        }
        Err(err) => gateway_error(&request, err),
    }
}

pub(in crate::app::admin) async fn delete_model(
    State(state): State<AppState>,
    Path(row_id): Path<i64>,
    request: Request,
) -> Response {
    let rows = match models(&state).list().await {
        Ok(rows) => rows,
        Err(err) => return gateway_error(&request, err),
    };
    let Some(row) = rows.iter().find(|row| row.id == row_id) else {
        return gateway_error(&request, GatewayError::PoolModelNotFound);
    };
    let templates = match bound_templates(&state, &row.settings.model_ref.to_string()).await {
        Ok(templates) => templates,
        Err(err) => return gateway_error(&request, err),
    };
    if !templates.is_empty() {
        return gateway_error(&request, GatewayError::PoolModelInUse(templates));
    }
    match is_server_default(&state, &row.settings.model_ref.to_string()).await {
        Ok(false) => {}
        Ok(true) => return error(&request, StatusCode::CONFLICT, "provider_is_default"),
        Err(err) => return gateway_error(&request, err),
    }
    let aliases = match aliases_of(&state, &row.settings.model_ref.to_string()).await {
        Ok(aliases) => aliases,
        Err(err) => return gateway_error(&request, err),
    };
    if !aliases.is_empty() {
        return gateway_error(&request, GatewayError::ModelAliased(aliases));
    }
    match models(&state).delete(row_id).await {
        Ok(()) => {
            let _ = crate::services::task_flow::sync_orchestrator_from_state(&state).await;
            Json(serde_json::json!({ "deleted": true })).into_response()
        }
        Err(err) => gateway_error(&request, err),
    }
}
