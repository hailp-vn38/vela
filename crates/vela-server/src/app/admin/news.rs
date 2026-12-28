//! Admin routes for the separately stored News workspace.

use super::{AppState, common};
use ::news::{
    ArticleQuery, NewSource, NewsError, NewsSettingsPatch, SourcePatch, TopicInput, TopicPatch,
};
use axum::{
    Json, Router,
    extract::{Path, Query, Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post, put},
};
use serde::Deserialize;

#[derive(Deserialize)]
struct ArticleListQuery {
    topic: Option<String>,
    source: Option<i64>,
    q: Option<String>,
    page: Option<usize>,
}

#[derive(Deserialize)]
struct ArticleDetailQuery {
    /// `false` returns the original at once instead of waiting for a missing translation.
    #[serde(default = "default_true")]
    translate: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Deserialize)]
struct TestFeedInput {
    rss_url: String,
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/news/articles", get(list_articles))
        .route("/news/articles/{id}", get(article_detail))
        .route("/news/refresh", post(refresh))
        .route("/news/runs/latest", get(latest_run))
        .route("/news/sources", get(list_sources).post(create_source))
        .route("/news/sources/test", post(test_source))
        .route(
            "/news/sources/{id}",
            put(update_source).delete(delete_source),
        )
        .route("/news/topics", get(list_topics).post(create_topic))
        .route("/news/topics/{id}", put(update_topic).delete(delete_topic))
        .route("/news/settings", get(get_settings).put(update_settings))
        .route("/news/llm-providers", get(list_llm_providers))
}

async fn list_articles(
    State(state): State<AppState>,
    Query(query): Query<ArticleListQuery>,
    request: Request,
) -> Response {
    let Some(news) = state.news.as_ref() else {
        return unavailable(&request);
    };
    let query = ArticleQuery {
        topic: query.topic,
        source: query.source,
        q: query.q,
        page: query.page.unwrap_or(1),
    };
    match news.articles(&query) {
        Ok(page) => Json(page).into_response(),
        Err(error) => news_error(&request, error),
    }
}

async fn article_detail(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Query(query): Query<ArticleDetailQuery>,
    request: Request,
) -> Response {
    let Some(news) = state.news.as_ref() else {
        return unavailable(&request);
    };
    let detail = if query.translate {
        news.article(id).await
    } else {
        news.article_without_translating(id).await
    };
    match detail {
        Ok(detail) => Json(detail).into_response(),
        Err(error) => news_error(&request, error),
    }
}

async fn refresh(State(state): State<AppState>, request: Request) -> Response {
    let Some(news) = state.news.as_ref() else {
        return unavailable(&request);
    };
    if !state
        .background_started
        .load(std::sync::atomic::Ordering::Acquire)
        || state.lifecycle.stopping().is_cancelled()
    {
        return common::error(
            &request,
            StatusCode::SERVICE_UNAVAILABLE,
            "news_scheduler_unavailable",
        );
    }
    let run_id = news.request_refresh();
    (
        StatusCode::ACCEPTED,
        Json(serde_json::json!({ "accepted": true, "run_id": run_id })),
    )
        .into_response()
}

async fn latest_run(State(state): State<AppState>, request: Request) -> Response {
    let Some(news) = state.news.as_ref() else {
        return unavailable(&request);
    };
    match news.latest_run() {
        Ok(run) => Json(run).into_response(),
        Err(error) => news_error(&request, error),
    }
}

async fn list_sources(State(state): State<AppState>, request: Request) -> Response {
    let Some(news) = state.news.as_ref() else {
        return unavailable(&request);
    };
    match news.sources().list() {
        Ok(sources) => Json(sources).into_response(),
        Err(error) => news_error(&request, error),
    }
}

async fn create_source(State(state): State<AppState>, request: Request) -> Response {
    let (request, input) = match common::json::<NewSource>(request).await {
        Ok(parsed) => parsed,
        Err(response) => return response,
    };
    let Some(news) = state.news.as_ref() else {
        return unavailable(&request);
    };
    match news.sources().add(input).await {
        Ok(source) => (StatusCode::CREATED, Json(source)).into_response(),
        Err(error) => news_error(&request, error),
    }
}

async fn update_source(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    request: Request,
) -> Response {
    let (request, patch) = match common::json::<SourcePatch>(request).await {
        Ok(parsed) => parsed,
        Err(response) => return response,
    };
    let Some(news) = state.news.as_ref() else {
        return unavailable(&request);
    };
    match news.sources().update(id, patch).await {
        Ok(source) => Json(source).into_response(),
        Err(error) => news_error(&request, error),
    }
}

async fn delete_source(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    request: Request,
) -> Response {
    let Some(news) = state.news.as_ref() else {
        return unavailable(&request);
    };
    match news.sources().remove(id) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(error) => news_error(&request, error),
    }
}

async fn test_source(State(state): State<AppState>, request: Request) -> Response {
    let (request, input) = match common::json::<TestFeedInput>(request).await {
        Ok(parsed) => parsed,
        Err(response) => return response,
    };
    let Some(news) = state.news.as_ref() else {
        return unavailable(&request);
    };
    match news.sources().test_feed(&input.rss_url).await {
        Ok(items) => Json(items).into_response(),
        Err(error) => news_error(&request, error),
    }
}

async fn list_topics(State(state): State<AppState>, request: Request) -> Response {
    let Some(news) = state.news.as_ref() else {
        return unavailable(&request);
    };
    match news.topics().list() {
        Ok(topics) => Json(topics).into_response(),
        Err(error) => news_error(&request, error),
    }
}

async fn create_topic(State(state): State<AppState>, request: Request) -> Response {
    let (request, input) = match common::json::<TopicInput>(request).await {
        Ok(parsed) => parsed,
        Err(response) => return response,
    };
    let Some(news) = state.news.as_ref() else {
        return unavailable(&request);
    };
    match news.topics().add(input) {
        Ok(topic) => (StatusCode::CREATED, Json(topic)).into_response(),
        Err(error) => news_error(&request, error),
    }
}

async fn update_topic(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    request: Request,
) -> Response {
    let (request, patch) = match common::json::<TopicPatch>(request).await {
        Ok(parsed) => parsed,
        Err(response) => return response,
    };
    let Some(news) = state.news.as_ref() else {
        return unavailable(&request);
    };
    match news.topics().update(id, patch) {
        Ok(topic) => Json(topic).into_response(),
        Err(error) => news_error(&request, error),
    }
}

async fn delete_topic(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    request: Request,
) -> Response {
    let Some(news) = state.news.as_ref() else {
        return unavailable(&request);
    };
    match news.topics().remove(id) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(error) => news_error(&request, error),
    }
}

async fn get_settings(State(state): State<AppState>, request: Request) -> Response {
    let Some(news) = state.news.as_ref() else {
        return unavailable(&request);
    };
    match news.settings() {
        Ok(settings) => Json(settings).into_response(),
        Err(error) => news_error(&request, error),
    }
}

async fn update_settings(State(state): State<AppState>, request: Request) -> Response {
    let (request, patch) = match common::json::<NewsSettingsPatch>(request).await {
        Ok(parsed) => parsed,
        Err(response) => return response,
    };
    let Some(news) = state.news.as_ref() else {
        return unavailable(&request);
    };
    if let Some(provider) = patch.llm_provider.as_deref().map(str::trim)
        && !provider.is_empty()
        && !llm_choices(&state)
            .await
            .iter()
            .any(|choice| choice.key == provider)
    {
        return common::error(&request, StatusCode::BAD_REQUEST, "invalid_news_request");
    }
    match news.update_settings(patch) {
        Ok(settings) => Json(settings).into_response(),
        Err(error) => news_error(&request, error),
    }
}

async fn list_llm_providers(State(state): State<AppState>, request: Request) -> Response {
    if state.news.is_none() {
        return unavailable(&request);
    }
    Json(llm_choices(&state).await).into_response()
}

async fn llm_choices(state: &AppState) -> Vec<crate::services::news::llm::NewsLlmChoice> {
    let Some(gateway) = state.background.model_gateway.as_ref() else {
        return Vec::new();
    };
    let default_ref =
        crate::services::news::llm::default_provider_ref(state.database.as_deref()).await;
    crate::services::news::llm::news_llm_choices(gateway, &default_ref)
}

fn unavailable(request: &Request) -> Response {
    common::error(request, StatusCode::SERVICE_UNAVAILABLE, "news_unavailable")
}

fn news_error(request: &Request, error: NewsError) -> Response {
    let (status, code) = match error {
        NewsError::NotFound(_) => (StatusCode::NOT_FOUND, "not_found"),
        NewsError::Conflict(_) => (StatusCode::CONFLICT, "conflict"),
        NewsError::InvalidInput(_) | NewsError::InvalidUrl | NewsError::BlockedAddress => {
            (StatusCode::BAD_REQUEST, "invalid_news_request")
        }
        NewsError::InvalidFeed | NewsError::Feed(_) | NewsError::FeedStatus(_) => {
            (StatusCode::BAD_GATEWAY, "news_upstream_failed")
        }
        NewsError::Store(_) | NewsError::Io(_) | NewsError::SchemaVersion(_) => {
            (StatusCode::INTERNAL_SERVER_ERROR, "news_unavailable")
        }
    };
    common::error(request, status, code)
}

#[cfg(test)]
mod tests;
