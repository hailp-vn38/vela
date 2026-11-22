use super::{auth, models};
use crate::app::{AppState, admin::request_id};
use axum::{
    Router,
    extract::DefaultBodyLimit,
    middleware,
    routing::get,
};

/// Request bodies on `/v1` are capped at 4 MiB.
const MAX_BODY: usize = 4 * 1024 * 1024;

pub(in crate::app) fn router(state: AppState) -> Router<AppState> {
    Router::new()
        .route("/models", get(models::list))
        .route("/models/{*id}", get(models::get))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            auth::authenticate,
        ))
        .layer(DefaultBodyLimit::max(MAX_BODY))
        .layer(middleware::from_fn(request_id))
        .with_state(state)
}
