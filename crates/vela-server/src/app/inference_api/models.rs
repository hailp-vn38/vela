//! `GET /v1/models` and `GET /v1/models/{id}`.

use super::error::{self, ErrorKind};
use crate::{
    app::AppState,
    services::inference_api::{InferenceError, catalog::ApiModel},
};
use axum::{
    Json,
    extract::{Path, Request, State},
    response::{IntoResponse, Response},
};

pub(super) async fn list(State(state): State<AppState>, request: Request) -> Response {
    match state.inference_api.models().await {
        Ok(models) => Json(serde_json::json!({
            "object": "list",
            "data": models.iter().map(model_json).collect::<Vec<_>>(),
        }))
        .into_response(),
        Err(cause) => error::response(&request, ErrorKind::from(cause)),
    }
}

pub(super) async fn get(
    State(state): State<AppState>,
    Path(model_id): Path<String>,
    request: Request,
) -> Response {
    match state.inference_api.models().await {
        Ok(models) => match models.iter().find(|model| model.model_id == model_id) {
            Some(model) => Json(model_json(model)).into_response(),
            None => error::response(&request, ErrorKind::from(InferenceError::ModelNotFound)),
        },
        Err(cause) => error::response(&request, ErrorKind::from(cause)),
    }
}

fn model_json(model: &ApiModel) -> serde_json::Value {
    serde_json::json!({
        "id": model.model_id,
        "object": "model",
        "created": model.created_at,
        "owned_by": model.vendor.as_str(),
    })
}
