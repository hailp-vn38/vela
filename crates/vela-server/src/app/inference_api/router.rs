use super::{auth, chat, models, responses, speech};
use crate::app::{AppState, admin::request_id};
use axum::{
    Router,
    extract::DefaultBodyLimit,
    middleware,
    routing::{get, post},
};

/// Request bodies on `/v1` are capped at 4 MiB.
pub(super) const MAX_BODY: usize = 4 * 1024 * 1024;

pub(in crate::app) fn router(state: AppState) -> Router<AppState> {
    Router::new()
        .route("/models", get(models::list))
        .route("/models/{*id}", get(models::get))
        .route("/chat/completions", post(chat::create))
        .route("/responses", post(responses::create))
        .route("/audio/speech", post(speech::create))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            auth::authenticate,
        ))
        .layer(DefaultBodyLimit::max(MAX_BODY))
        .layer(middleware::from_fn(request_id))
        .with_state(state)
}
