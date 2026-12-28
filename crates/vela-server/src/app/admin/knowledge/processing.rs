//! Admin HTTP handlers for Knowledge Processing routes backed by `orchestrator` and `wiki`.
use super::{knowledge_unavailable, open_wiki, *};
use serde::Deserialize;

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
