use super::jobs::all_tasks;
use super::{require_orchestrator, task_failure, *};
use crate::services::task_flow::admin_views::{ArtifactView, flow_id_of};
use crate::services::task_flow::artifact_kind::TaskArtifactKind;
use crate::services::task_flow::{CatalogEntry, project_artifact_catalog_page};
use orchestrator::{ArtifactRole, ScopeFilter, TaskFilter};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::app::admin) struct ArtifactQuery {
    page: Option<u32>,
    page_size: Option<u32>,
    kind: Option<String>,
    role: Option<String>,
    job_id: Option<String>,
    task_id: Option<String>,
    flow_id: Option<String>,
    agent_id: Option<String>,
    q: Option<String>,
}

pub(in crate::app::admin) async fn list_artifacts(
    State(state): State<AppState>,
    Query(query): Query<ArtifactQuery>,
    request: Request,
) -> Response {
    let page = query.page.unwrap_or(1).max(1);
    let size = query.page_size.unwrap_or(30).clamp(1, 200);
    let Some(orch) = state.background.orchestrator.as_ref() else {
        return Json(project_artifact_catalog_page(&[], 0, page, size)).into_response();
    };

    let parse = |raw: &Option<String>| {
        raw.as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty() && *s != "all")
            .map(str::to_owned)
    };
    let kind = match parse(&query.kind) {
        Some(raw) => match TaskArtifactKind::parse(&raw) {
            Some(k) => Some(k),
            None => return error(&request, StatusCode::BAD_REQUEST, "invalid_arguments"),
        },
        None => None,
    };
    let role = match parse(&query.role).as_deref() {
        Some("primary") => Some(ArtifactRole::Primary),
        Some("intermediate") => Some(ArtifactRole::Intermediate),
        Some(_) => return error(&request, StatusCode::BAD_REQUEST, "invalid_arguments"),
        None => None,
    };
    let task_id = query.job_id.clone().or(query.task_id.clone());
    let needle = query.q.as_deref().map(str::to_lowercase);

    let tasks = match all_tasks(orch, TaskFilter::default()).await {
        Ok(tasks) => tasks,
        Err(e) => return task_failure(&request, e),
    };
    let mut entries = Vec::new();
    for task in tasks
        .iter()
        .filter(|task| task_id.as_deref().is_none_or(|id| task.id == id))
        .filter(|task| {
            query
                .flow_id
                .as_deref()
                .is_none_or(|f| flow_id_of(task) == f)
        })
    {
        let Ok(artifacts) = orch
            .tasks()
            .list_artifacts(&task.id, &ScopeFilter::Any)
            .await
        else {
            continue;
        };
        for family in &artifacts {
            let view = ArtifactView::new(&task.id, family);
            let keep = kind.is_none_or(|k| view.kind == k)
                && role.is_none_or(|r| view.role == r)
                && query
                    .agent_id
                    .as_deref()
                    .is_none_or(|a| view.producer_agent_id == a)
                && needle.as_deref().is_none_or(|n| {
                    view.name.to_lowercase().contains(n) || task.title.to_lowercase().contains(n)
                });
            if keep {
                entries.push(CatalogEntry::new(task, view));
            }
        }
    }
    entries.sort_by_key(|entry| std::cmp::Reverse(entry.artifact.created_at));
    let offset = (page - 1).saturating_mul(size) as usize;
    Json(project_artifact_catalog_page(&entries, offset, page, size)).into_response()
}

pub(in crate::app::admin) async fn artifact(
    State(state): State<AppState>,
    Path((id, artifact_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let orch = match require_orchestrator(&state, &request) {
        Ok(orch) => orch,
        Err(resp) => return resp,
    };
    match orch
        .tasks()
        .read_artifact_bytes(&id, &ScopeFilter::Any, &artifact_id)
        .await
    {
        Ok((meta, bytes)) => {
            let safe_filename: String = meta
                .name
                .chars()
                .filter(|c| c.is_ascii() && !c.is_ascii_control() && !matches!(c, '"' | '\\'))
                .collect();
            let safe_filename = if safe_filename.is_empty() {
                "artifact".to_string()
            } else {
                safe_filename
            };
            let disposition = format!("inline; filename=\"{safe_filename}\"");
            let etag = format!("\"{}\"", meta.sha256);
            (
                StatusCode::OK,
                [
                    (axum::http::header::CONTENT_TYPE, meta.mime_type),
                    (axum::http::header::CONTENT_DISPOSITION, disposition),
                    (axum::http::header::ETAG, etag),
                    (
                        axum::http::header::CACHE_CONTROL,
                        "private, no-store".to_string(),
                    ),
                ],
                bytes,
            )
                .into_response()
        }
        Err(e) => task_failure(&request, e),
    }
}
