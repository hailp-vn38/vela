//! `GET /v1/models` and `GET /v1/models/{id}`.

use super::error;
use crate::{
    app::AppState,
    services::inference_api::{InferenceError, catalog::ApiModel, speech::catalog::SpeechModel},
};
use axum::{
    Json,
    extract::{Path, Request, State},
    response::{IntoResponse, Response},
};

pub(super) async fn list(State(state): State<AppState>, request: Request) -> Response {
    let listed = async {
        let models = state.inference_api.models().await?;
        Ok::<_, InferenceError>((models, state.inference_api.speech_models().await?))
    };
    match listed.await {
        Ok((models, speech)) => {
            let mut data = Vec::with_capacity(models.len() * 2 + speech.len() + 1);
            for model in &models {
                data.push(model_json(&model.model_id, model));
                if let Some(alias) = &model.alias {
                    data.push(model_json(alias, model));
                }
            }
            for model in &speech {
                data.push(speech_json(&model.model_id, model));
                if model.is_default {
                    data.push(speech_json("tts", model));
                }
            }
            Json(serde_json::json!({ "object": "list", "data": data })).into_response()
        }
        Err(cause) => error::response(&request, cause),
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
        Err(InferenceError::ModelNotFound) => {
            match state.inference_api.resolve_speech_model(&model_id).await {
                Ok(model) => Json(speech_json(&model_id, &model)).into_response(),
                Err(cause) => error::response(&request, cause),
            }
        }
        Err(cause) => error::response(&request, cause),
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

/// TTS providers carry no creation time in the desired state, so `created` is 0.
fn speech_json(id: &str, model: &SpeechModel) -> serde_json::Value {
    serde_json::json!({
        "id": id,
        "object": "model",
        "created": 0,
        "owned_by": model.provider.adapter,
    })
}
