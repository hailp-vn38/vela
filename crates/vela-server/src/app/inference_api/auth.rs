//! Bearer authentication for `/v1`: exactly one `Authorization: Bearer <key>` header.

use super::error;
use crate::{
    app::AppState,
    services::inference_api::{Caller, InferenceError},
};
use axum::{
    extract::{Request, State},
    http::header,
    middleware::Next,
    response::Response,
};

pub(super) async fn authenticate(
    State(state): State<AppState>,
    mut request: Request,
    next: Next,
) -> Response {
    let headers: Vec<_> = request
        .headers()
        .get_all(header::AUTHORIZATION)
        .iter()
        .collect();
    let bearer = match headers.as_slice() {
        [single] => single
            .to_str()
            .ok()
            .and_then(|value| value.strip_prefix("Bearer "))
            .map(str::trim)
            .filter(|value| !value.is_empty()),
        _ => None,
    };
    let Some(bearer) = bearer else {
        return error::response(&request, InferenceError::InvalidApiKey);
    };
    match state.inference_api.authenticate(bearer).await {
        Ok(caller) => {
            request.extensions_mut().insert::<Caller>(caller);
            next.run(request).await
        }
        Err(cause) => error::response(&request, cause),
    }
}
