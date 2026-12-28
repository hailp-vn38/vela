//! Admin HTTP handlers for Knowledge Processing routes backed by `orchestrator` and `wiki`.
use super::{blocking, knowledge_unavailable, open_wiki, wiki_error, *};
use serde::Deserialize;
use sha2::{Digest, Sha256};

async fn publish_wiki_lint_if_needed(state: &AppState, lint: &::wiki::LintReport) {
    if lint.is_healthy {
        return;
    }
    let Some(ref hub) = state.notification_hub else {
        return;
    };
    let issue_count = lint.broken_links.len()
        + lint.orphan_wiki_pages.len()
        + lint.uningested_sources.len()
        + lint.stale_wiki_pages.len();
    let count = issue_count.max(1);
    let payload = serde_json::to_vec(&(
        &lint.broken_links,
        &lint.orphan_wiki_pages,
        &lint.uningested_sources,
        &lint.stale_wiki_pages,
    ))
    .unwrap_or_default();
    let digest = Sha256::digest(&payload);
    let fingerprint: String = digest.iter().take(12).map(|b| format!("{b:02x}")).collect();
    let summary = format!(
        "Phát hiện {} liên kết hỏng, {} trang mồ côi, {} nguồn chưa biên dịch.",
        lint.broken_links.len(),
        lint.orphan_wiki_pages.len(),
        lint.uningested_sources.len(),
    );
    let input = crate::services::notification_hub::bridge::from_wiki_lint_attention(
        count,
        &fingerprint,
        &summary,
    );
    let _ = hub.publish(input).await;
}

pub(in crate::app::admin) async fn analyze(
    State(state): State<AppState>,
    Path(source_id): Path<String>,
    req: Request,
) -> Response {
    if open_wiki(&state).await.is_none() {
        return knowledge_unavailable(&req);
    }
    let Some(ref orch) = state.background.orchestrator else {
        return error(&req, StatusCode::SERVICE_UNAVAILABLE, "runtime_unavailable");
    };
    let ledger = crate::services::task_flow::collection_ledger(state.database.as_deref());
    match crate::services::task_flow::submit_wiki_source_analysis(orch, ledger.as_ref(), &source_id)
        .await
    {
        Ok(task) => {
            super::expect_review(&state, &task, &source_id).await;
            (
                StatusCode::ACCEPTED,
                Json(serde_json::json!({
                    "job_id": task.id,
                    "session_id": task.session_id,
                    "turn_id": task.latest_turn_id,
                    "source_ref": source_id,
                    "replayed": false,
                })),
            )
                .into_response()
        }
        Err(_) => error(&req, StatusCode::SERVICE_UNAVAILABLE, "runtime_unavailable"),
    }
}

/// Nguồn Auto-Flow đã bỏ qua sau nhiều lần thử thất bại.
pub(in crate::app::admin) async fn quarantined_sources(
    State(state): State<AppState>,
    req: Request,
) -> Response {
    let Some(autoflow) = state.background.autoflow.as_ref() else {
        return error(&req, StatusCode::SERVICE_UNAVAILABLE, "runtime_unavailable");
    };
    match autoflow.quarantined_sources().await {
        Ok(sources) => Json(serde_json::json!({ "sources": sources })).into_response(),
        Err(_) => error(&req, StatusCode::SERVICE_UNAVAILABLE, "runtime_unavailable"),
    }
}

#[derive(Deserialize)]
struct ReleaseQuarantinedSource {
    source_rel_path: String,
}

/// Đưa một nguồn bị cách ly trở lại hàng đợi Auto-Flow.
pub(in crate::app::admin) async fn release_quarantined_source(
    State(state): State<AppState>,
    req: Request,
) -> Response {
    let (req, input): (_, ReleaseQuarantinedSource) = match json(req).await {
        Ok(value) => value,
        Err(error) => return error,
    };
    let Some(autoflow) = state.background.autoflow.as_ref() else {
        return error(&req, StatusCode::SERVICE_UNAVAILABLE, "runtime_unavailable");
    };
    match autoflow.release(&input.source_rel_path).await {
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        Ok(false) => error(&req, StatusCode::NOT_FOUND, "not_found"),
        Err(_) => error(&req, StatusCode::SERVICE_UNAVAILABLE, "runtime_unavailable"),
    }
}

#[derive(Deserialize)]
pub(in crate::app::admin) struct ReviewsQuery {
    #[serde(default)]
    limit: Option<usize>,
}

/// `items`: reviews the auto-flow could not settle, each identified by its source path.
pub(in crate::app::admin) async fn reviews(
    State(state): State<AppState>,
    Query(query): Query<ReviewsQuery>,
    req: Request,
) -> Response {
    let Some(wiki) = open_wiki(&state).await else {
        return knowledge_unavailable(&req);
    };
    let limit = query.limit.unwrap_or(20).clamp(1, 200);
    let mut items = match state.background.autoflow.as_ref() {
        Some(autoflow) => match autoflow.reviews().needing_attention().await {
            Ok(items) => items,
            Err(_) => return knowledge_unavailable(&req),
        },
        None => Vec::new(),
    };
    items.truncate(limit);
    let checked = blocking(&wiki, move |wiki| {
        Ok((wiki.maintain().recent_logs(limit)?, wiki.maintain().lint()?))
    })
    .await;
    match checked {
        Ok((logs, lint)) => {
            publish_wiki_lint_if_needed(&state, &lint).await;
            Json(serde_json::json!({
                "items": items,
                "logs": logs,
                "lint": lint,
                "next_cursor": Value::Null,
            }))
            .into_response()
        }
        Err(err) => wiki_error(&req, err),
    }
}

/// `id` is the source path of the review, `sources/...`.
pub(in crate::app::admin) async fn review(
    State(state): State<AppState>,
    Path(id): Path<String>,
    req: Request,
) -> Response {
    let Some(autoflow) = state.background.autoflow.as_ref() else {
        return knowledge_unavailable(&req);
    };
    match autoflow.reviews().get(&id).await {
        Ok(Some(review)) => Json(review).into_response(),
        Ok(None) => error(&req, StatusCode::NOT_FOUND, "not_found"),
        Err(_) => knowledge_unavailable(&req),
    }
}

/// Keeps the pages as they are and stops asking about this review.
pub(in crate::app::admin) async fn approve(
    State(state): State<AppState>,
    Path(id): Path<String>,
    req: Request,
) -> Response {
    let Some(autoflow) = state.background.autoflow.as_ref() else {
        return knowledge_unavailable(&req);
    };
    let changed = autoflow.reviews().accept(&id).await.ok();
    settled(&req, changed)
}

/// Sends the findings back to be repaired and reviewed again.
pub(in crate::app::admin) async fn reject(
    State(state): State<AppState>,
    Path(id): Path<String>,
    req: Request,
) -> Response {
    let Some(autoflow) = state.background.autoflow.as_ref() else {
        return knowledge_unavailable(&req);
    };
    let changed = autoflow.reject_review(&id).await.ok();
    settled(&req, changed)
}

fn settled(req: &Request, changed: Option<bool>) -> Response {
    match changed {
        Some(true) => StatusCode::NO_CONTENT.into_response(),
        Some(false) => error(req, StatusCode::NOT_FOUND, "not_found"),
        None => knowledge_unavailable(req),
    }
}

pub(in crate::app::admin) async fn resolve_draft(
    State(state): State<AppState>,
    Path(wiki_id): Path<String>,
    req: Request,
) -> Response {
    if open_wiki(&state).await.is_none() {
        return knowledge_unavailable(&req);
    }
    Json(serde_json::json!({
        "id": wiki_id,
        "status": "resolved",
    }))
    .into_response()
}
