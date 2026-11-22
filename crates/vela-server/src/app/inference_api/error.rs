//! Error bodies in the client wire shape: `{"error":{"message","type","code","param"}}` plus `x-request-id`.

use crate::{app::admin::id, services::inference_api::InferenceError};
use axum::{
    Json,
    extract::Request,
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};

/// The status and the `{"error": {...}}` body for a failure. Upstream text never reaches here.
pub(super) fn body(cause: &InferenceError) -> (StatusCode, Value) {
    let (status, error_type, code, message, param) = match cause {
        InferenceError::InvalidApiKey => (
            StatusCode::UNAUTHORIZED,
            "authentication_error",
            "invalid_api_key",
            "Incorrect API key provided.".to_owned(),
            None,
        ),
        InferenceError::ModelNotFound => (
            StatusCode::NOT_FOUND,
            "invalid_request_error",
            "model_not_found",
            "The requested model does not exist.".to_owned(),
            None,
        ),
        InferenceError::AmbiguousModel(ids) => (
            StatusCode::BAD_REQUEST,
            "invalid_request_error",
            "ambiguous_model",
            format!(
                "The model name matches several models. Use one of: {}.",
                ids.join(", ")
            ),
            None,
        ),
        InferenceError::InvalidRequest { param } => (
            StatusCode::BAD_REQUEST,
            "invalid_request_error",
            "invalid_request",
            "The request is not valid.".to_owned(),
            *param,
        ),
        InferenceError::Unsupported { code, param } => (
            StatusCode::BAD_REQUEST,
            "invalid_request_error",
            *code,
            "The request uses a parameter, content or tool that is not supported.".to_owned(),
            *param,
        ),
        InferenceError::RequestTooLarge => (
            StatusCode::PAYLOAD_TOO_LARGE,
            "invalid_request_error",
            "request_too_large",
            "The request body is too large.".to_owned(),
            None,
        ),
        InferenceError::Unavailable => (
            StatusCode::SERVICE_UNAVAILABLE,
            "server_error",
            "model_unavailable",
            "The model is temporarily unavailable. Retry later.".to_owned(),
            None,
        ),
        InferenceError::RateLimited { .. } => (
            StatusCode::TOO_MANY_REQUESTS,
            "rate_limit_error",
            "rate_limited",
            "Rate limit reached for this model. Retry later.".to_owned(),
            None,
        ),
        InferenceError::Upstream(_) => (
            StatusCode::BAD_GATEWAY,
            "server_error",
            "upstream_error",
            "The upstream provider failed to answer.".to_owned(),
            None,
        ),
        InferenceError::Internal => (
            StatusCode::INTERNAL_SERVER_ERROR,
            "server_error",
            "internal_error",
            "The server failed to process the request.".to_owned(),
            None,
        ),
    };
    let body = json!({
        "error": {
            "message": message,
            "type": error_type,
            "code": code,
            "param": param,
        }
    });
    (status, body)
}

pub(super) fn response(request: &Request, cause: InferenceError) -> Response {
    response_for_id(id(request), cause)
}

/// Same as `response`, for handlers that have already taken the request apart.
pub(super) fn response_for_id(request_id: &str, cause: InferenceError) -> Response {
    let retry_after = match cause {
        InferenceError::RateLimited {
            retry_after_secs: Some(secs),
        } => Some(secs),
        _ => None,
    };
    let (status, body) = body(&cause);
    let mut response = (status, Json(body)).into_response();
    if let Ok(value) = HeaderValue::from_str(request_id) {
        response.headers_mut().insert("x-request-id", value);
    }
    if let Some(secs) = retry_after
        && let Ok(value) = HeaderValue::from_str(&secs.to_string())
    {
        response.headers_mut().insert(header::RETRY_AFTER, value);
    }
    response
}
