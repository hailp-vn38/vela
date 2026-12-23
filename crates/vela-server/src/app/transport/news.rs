//! Headlines and article photos for registered Devices.
//!
//! Like `/voice/ota`, a request is admitted by its `Device-Id`: the Device must be registered and
//! enabled. No bearer is asked for, because OTA hands it to the same Device ID.
use super::vision::required_header;
use crate::{app::AppState, database::DeviceRegistration};
use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use news::{News, NewsError};

pub async fn headlines(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let news = match admitted(&state, &headers).await {
        Ok(news) => news,
        Err(response) => return response,
    };
    match news.headlines() {
        Ok(headlines) => Json(headlines).into_response(),
        Err(error) => news_error(error),
    }
}

/// 720 × 316 pixels of blue, green, red bytes, so the Device needs no image decoder.
pub async fn photo(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> Response {
    let news = match admitted(&state, &headers).await {
        Ok(news) => news,
        Err(response) => return response,
    };
    match news.article_photo(id).await {
        Ok(Some(pixels)) => {
            ([(header::CONTENT_TYPE, "application/octet-stream")], pixels).into_response()
        }
        Ok(None) => failure(StatusCode::NOT_FOUND, "no_photo"),
        Err(error) => news_error(error),
    }
}

#[allow(clippy::result_large_err)] // The error is the HTTP response itself, returned once.
async fn admitted<'a>(state: &'a AppState, headers: &HeaderMap) -> Result<&'a News, Response> {
    let device_id = required_header(headers, "device-id")
        .ok_or_else(|| failure(StatusCode::BAD_REQUEST, "invalid_device_identity"))?;
    let unavailable = || failure(StatusCode::SERVICE_UNAVAILABLE, "database_unavailable");
    let database = state.database.as_ref().ok_or_else(unavailable)?;
    match database.device_registration(device_id).await {
        Ok(DeviceRegistration::Registered) => {}
        Ok(DeviceRegistration::Blocked | DeviceRegistration::Unknown) => {
            return Err(failure(StatusCode::FORBIDDEN, "device_not_admitted"));
        }
        Err(_) => return Err(unavailable()),
    }
    state
        .news
        .as_ref()
        .ok_or_else(|| failure(StatusCode::SERVICE_UNAVAILABLE, "news_unavailable"))
}

fn news_error(error: NewsError) -> Response {
    match error {
        NewsError::NotFound(_) => failure(StatusCode::NOT_FOUND, "not_found"),
        NewsError::Store(_) | NewsError::Io(_) | NewsError::SchemaVersion(_) => {
            failure(StatusCode::INTERNAL_SERVER_ERROR, "news_unavailable")
        }
        _ => failure(StatusCode::BAD_GATEWAY, "news_upstream_failed"),
    }
}

fn failure(status: StatusCode, code: &'static str) -> Response {
    (
        status,
        Json(serde_json::json!({ "error": { "code": code } })),
    )
        .into_response()
}

#[cfg(test)]
#[path = "news_tests.rs"]
mod tests;
