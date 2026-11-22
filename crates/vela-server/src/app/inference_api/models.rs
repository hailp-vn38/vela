//! `GET /v1/models` and `GET /v1/models/{id}`.

use super::error::{self, ErrorKind};
use crate::{app::AppState, services::inference_api::catalog::ApiModel};
use axum::{
    Json,
    extract::{Path, Request, State},
    response::{IntoResponse, Response},
};

pub(super) async fn list(State(state): State<AppState>, request: Request) -> Response {
    match state.inference_api.models().await {
        Ok(models) => {
            let mut data = Vec::with_capacity(models.len() * 2);
            for model in &models {
                data.push(model_json(&model.model_id, model));
                if let Some(alias) = &model.alias {
                    data.push(model_json(alias, model));
                }
            }
            Json(serde_json::json!({ "object": "list", "data": data })).into_response()
        }
        Err(cause) => error::response(&request, ErrorKind::from(cause)),
    }
}

pub(super) async fn get(
    State(state): State<AppState>,
    Path(model_id): Path<String>,
    request: Request,
) -> Response {
    match state.inference_api.resolve(&model_id).await {
        Ok(model) => {
            let id = if model.alias.as_deref() == Some(model_id.as_str()) {
                model_id.as_str()
            } else {
                model.model_id.as_str()
            };
            Json(model_json(id, &model)).into_response()
        }
        Err(cause) => error::response(&request, ErrorKind::from(cause)),
    }
}

/// An entry for `id`, which is either the model's API Model Id or its alias.
fn model_json(id: &str, model: &ApiModel) -> serde_json::Value {
    serde_json::json!({
        "id": id,
        "object": "model",
        "created": model.created_at,
        "owned_by": model.vendor.as_str(),
    })
}
