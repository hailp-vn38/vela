//! OpenAI-shaped error bodies: `{"error":{"message","type","code","param"}}` plus `x-request-id`.

use crate::{app::admin::id, services::inference_api::InferenceError};
use axum::{
    Json,
    extract::Request,
    http::{HeaderValue, StatusCode},
    response::{IntoResponse, Response},
};

#[derive(Clone, Copy)]
pub(super) enum ErrorKind {
    InvalidApiKey,
    ModelNotFound,
    Internal,
}

impl From<InferenceError> for ErrorKind {
    fn from(cause: InferenceError) -> Self {
        match cause {
            InferenceError::InvalidApiKey => Self::InvalidApiKey,
            InferenceError::ModelNotFound => Self::ModelNotFound,
            InferenceError::Internal => Self::Internal,
        }
    }
}

impl ErrorKind {
    fn parts(self) -> (StatusCode, &'static str, &'static str, &'static str) {
        match self {
            Self::InvalidApiKey => (
                StatusCode::UNAUTHORIZED,
                "authentication_error",
                "invalid_api_key",
                "Incorrect API key provided.",
            ),
            Self::ModelNotFound => (
                StatusCode::NOT_FOUND,
                "invalid_request_error",
                "model_not_found",
                "The requested model does not exist.",
            ),
            Self::Internal => (
                StatusCode::INTERNAL_SERVER_ERROR,
                "server_error",
                "internal_error",
                "The server failed to process the request.",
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
