//! OpenAI-shaped error bodies: `{"error":{"message","type","code","param"}}` plus `x-request-id`.

use crate::{app::admin::id, services::inference_api::InferenceError};
use axum::{
    Json,
    extract::Request,
    http::{HeaderValue, StatusCode},
    response::{IntoResponse, Response},
};

pub(super) enum ErrorKind {
    InvalidApiKey,
    ModelNotFound,
    AmbiguousModel(Vec<String>),
    Internal,
}

impl From<InferenceError> for ErrorKind {
    fn from(cause: InferenceError) -> Self {
        match cause {
            InferenceError::InvalidApiKey => Self::InvalidApiKey,
            InferenceError::ModelNotFound => Self::ModelNotFound,
            InferenceError::AmbiguousModel(ids) => Self::AmbiguousModel(ids),
            InferenceError::Internal => Self::Internal,
        }
    }
}

impl ErrorKind {
    fn parts(self) -> (StatusCode, &'static str, &'static str, String) {
        match self {
            Self::InvalidApiKey => (
                StatusCode::UNAUTHORIZED,
                "authentication_error",
                "invalid_api_key",
                "Incorrect API key provided.".to_owned(),
            ),
            Self::ModelNotFound => (
                StatusCode::NOT_FOUND,
                "invalid_request_error",
                "model_not_found",
                "The requested model does not exist.".to_owned(),
            ),
            Self::AmbiguousModel(ids) => (
                StatusCode::BAD_REQUEST,
                "invalid_request_error",
                "ambiguous_model",
                format!(
                    "The model name matches several models. Use one of: {}.",
                    ids.join(", ")
                ),
            ),
            Self::Internal => (
                StatusCode::INTERNAL_SERVER_ERROR,
                "server_error",
                "internal_error",
                "The server failed to process the request.".to_owned(),
            ),
        }
    }
}

pub(super) fn response(request: &Request, kind: ErrorKind) -> Response {
    let (status, error_type, code, message) = kind.parts();
    let body = serde_json::json!({
        "error": {
            "message": message,
            "type": error_type,
            "code": code,
            "param": null,
        }
    });
    let mut response = (status, Json(body)).into_response();
    if let Ok(value) = HeaderValue::from_str(id(request)) {
        response.headers_mut().insert("x-request-id", value);
    }
    response
}
