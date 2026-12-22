use super::{
    attachments::{
        JobAttachmentInput, JobAttachmentMediaKind, MAX_JOB_ATTACHMENT_BYTES, MAX_JOB_ATTACHMENTS,
        decode_attachment_base64, sanitize_job_attachment_name, valid_attachment_mime_for_kind,
    },
    require_orchestrator, task_failure, *,
};
use crate::services::task_flow::{
    SessionRuns, apply_session_runs_to_events, apply_session_runs_to_job, load_session_runs,
    project_task_events, project_task_to_admin_job,
};
use orchestrator::{
    CallerContext, CreateTask, FeedItem, MessageRole, MessageView, Orchestrator, PageRequest,
    ResolveStuckTool, ScopeFilter, StuckToolDecision, Task, TaskDetail, TaskEvent, TaskFilter,
    TaskRecipeRequest, TaskSource, TaskStatus,
};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::app::admin) struct RecipeInput {
    id: String,
    #[serde(default)]
    params: Value,
}

/// Every Task matching `filter` (cursor pages followed to the end): the Admin list is small and
/// shows a total, which the crate's cursor pages do not carry.
pub(super) async fn all_tasks(
    orch: &Orchestrator,
    mut filter: TaskFilter,
) -> Result<Vec<Task>, orchestrator::OrchestratorError> {
    filter.scope = ScopeFilter::Any;
    filter.limit = Some(u32::MAX);
    let mut tasks = Vec::new();
    loop {
        let page = orch.tasks().list(&filter).await?;
        tasks.extend(page.items);
        match page.next_cursor {
            Some(cursor) => filter.cursor = Some(cursor),
            None => return Ok(tasks),
        }
    }
}

/// Up to `size` Tasks from `filter.offset`. The crate clamps one page to its own page size, which
/// may be smaller than the Admin page.
async fn page_of_tasks(
    orch: &Orchestrator,
    mut filter: TaskFilter,
    size: usize,
) -> Result<Vec<Task>, orchestrator::OrchestratorError> {
    let mut tasks = Vec::new();
    while tasks.len() < size {
        let page = orch.tasks().list(&filter).await?;
        tasks.extend(page.items);
        match page.next_cursor {
            Some(cursor) => filter.cursor = Some(cursor),
            None => break,
        }
    }
    tasks.truncate(size);
    Ok(tasks)
}

fn message_json(message: &MessageView) -> Value {
    serde_json::json!({
        "id": message.id,
        "sequence": message.sequence,
        "role": match message.role {
            MessageRole::User => "user",
            MessageRole::Assistant => "assistant",
            _ => "tool",
        },
        "text": crate::services::task_flow::normalize_media_markdown_links(&message.text),
        "run_id": message.run_id,
        "tool_call_id": message.tool_call_id,
        "tool_calls": message.tool_calls.iter().map(|call| serde_json::json!({
            "call_id": call.call_id,
            "name": call.name,
            "arguments": call.arguments,
        })).collect::<Vec<_>>(),
    })
}

async fn session_runs(state: &AppState, detail: &TaskDetail) -> SessionRuns {
    let Some(orchestrator) = state.background.orchestrator.as_deref() else {
        return SessionRuns::new();
    };
    let caller = CallerContext::new(
        detail.task.owner_id.as_str(),
        detail.task.workspace_id.as_str(),
    );
    load_session_runs(orchestrator, &caller, detail).await
}

/// Admin job JSON whose usage and agent spans cover every attempt, not just the latest.
async fn project_job_with_history(
    state: &AppState,
    task: &Task,
    detail: Option<&TaskDetail>,
) -> Value {
    let mut job = project_task_to_admin_job(task, detail);
    if let Some(detail) = detail {
        apply_session_runs_to_job(&mut job, &session_runs(state, detail).await);
    }
    job
}

#[derive(Deserialize)]
pub(in crate::app::admin) struct CreateJobInput {
    #[serde(default)]
    pub goal: Option<String>,
    #[serde(default)]
    pub recipe: Option<RecipeInput>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub target_agent: Option<String>,
    #[serde(default)]
    pub related_wiki_links: Vec<String>,
    #[serde(default)]
    pub attachments: Vec<JobAttachmentInput>,
}

pub(in crate::app::admin) async fn recipes(
    State(state): State<AppState>,
    request: Request,
) -> Response {
    let orch = match require_orchestrator(&state, &request) {
        Ok(orch) => orch,
        Err(resp) => return resp,
    };
    Json(serde_json::json!({"items": orch.tasks().available_recipes()})).into_response()
}

fn extract_idempotency_key(
    headers: &axum::http::HeaderMap,
) -> Result<Option<String>, &'static str> {
    let Some(raw) = headers.get("Idempotency-Key") else {
        return Ok(None);
    };
    let s = raw.to_str().map_err(|_| "invalid_arguments")?.trim();
    if s.is_empty() || s.len() > 128 || !s.is_ascii() {
        return Err("invalid_arguments");
    }
    Ok(Some(s.to_owned()))
}

async fn lookup_idempotent_job(
    state: &AppState,
    orch: &Orchestrator,
    key: Option<&str>,
    fingerprint: &str,
) -> Result<Option<Value>, &'static str> {
    let Some(key) = key else {
        return Ok(None);
    };
    let existing = state
        .background
        .control
        .lock()
        .expect("admin_task_control mutex poisoned")
        .get_idempotent(key);
    let Some((saved_fp, task_id)) = existing else {
        return Ok(None);
    };
    if saved_fp != fingerprint {
        return Err("idempotency_key_conflict");
    }
    if let Ok(task) = orch.tasks().get(&task_id, &ScopeFilter::Any).await {
        let detail = orch.tasks().detail(&task.id, &ScopeFilter::Any).await.ok();
        return Ok(Some(
            project_job_with_history(state, &task, detail.as_ref()).await,
        ));
    }
    Ok(None)
}

fn store_idempotent_job(
    state: &AppState,
    key: Option<String>,
    fingerprint: String,
    task_id: String,
) {
    if let Some(key) = key {
        state
            .background
            .control
            .lock()
            .expect("admin_task_control mutex poisoned")
            .insert_idempotent(key, fingerprint, task_id);
    }
}

pub(in crate::app::admin) async fn create(
    State(state): State<AppState>,
    request: Request,
) -> Response {
    use sha2::{Digest, Sha256};

    let idempotency_key = match extract_idempotency_key(request.headers()) {
        Ok(v) => v,
        Err(code) => return error(&request, StatusCode::BAD_REQUEST, code),
    };
    let (request, input): (_, CreateJobInput) =
        match json_with_limit(request, MAX_JOB_CREATE_BODY).await {
            Ok(v) => v,
            Err(e) => return e,
        };
    let orch = match require_orchestrator(&state, &request) {
        Ok(orch) => orch,
        Err(resp) => return resp,
    };
    let goal = input.goal.as_deref().unwrap_or("").trim();
    if input.recipe.is_none() && goal.is_empty() {
        return error(&request, StatusCode::BAD_REQUEST, "invalid_arguments");
    }
    if input.recipe.is_some() && !input.attachments.is_empty() {
        return error(&request, StatusCode::BAD_REQUEST, "invalid_attachment");
    }
    if input.attachments.len() > MAX_JOB_ATTACHMENTS {
        return error(&request, StatusCode::BAD_REQUEST, "invalid_attachment");
    }

    let mut artifact_inputs = Vec::with_capacity(input.attachments.len());
    let mut attachment_digests = Vec::with_capacity(input.attachments.len());
    for att in input.attachments {
        let Some((clean_name, media_kind)) = sanitize_job_attachment_name(&att.name) else {
            return error(&request, StatusCode::BAD_REQUEST, "invalid_attachment");
        };
        if !valid_attachment_mime_for_kind(&att.mime_type, media_kind) {
            return error(&request, StatusCode::BAD_REQUEST, "invalid_attachment");
        }
        let bytes = match decode_attachment_base64(&att.data_base64) {
            Ok(b) => b,
            Err(code) => return error(&request, StatusCode::BAD_REQUEST, code),
        };
        if bytes.len() > MAX_JOB_ATTACHMENT_BYTES {
            return error(
                &request,
                StatusCode::PAYLOAD_TOO_LARGE,
                "attachment_too_large",
            );
        }
        let header_ok = match media_kind {
            JobAttachmentMediaKind::Wav => {
                crate::services::task_flow::tools::media::asr::audio_io::inspect_wav_bytes(&bytes)
                    .is_ok()
            }
            JobAttachmentMediaKind::Mp4 => {
                crate::services::task_flow::tools::media::asr::audio_io::inspect_mp4_bytes(&bytes)
                    .is_ok()
            }
        };
        if !header_ok {
            return error(&request, StatusCode::BAD_REQUEST, "invalid_attachment");
        }
        let mut hasher = Sha256::new();
        hasher.update(&bytes);
        let sha_hex: String = hasher
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        attachment_digests.push(format!("{clean_name}|{sha_hex}"));
        artifact_inputs.push(orchestrator::ArtifactInput::intermediate_bytes(
            clean_name,
            media_kind.canonical_mime(),
            bytes,
        ));
    }

    // A recipe Task without an explicit title is named by the orchestrator from its validated params.
    let title = input
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| {
            if input.recipe.is_some() {
                String::new()
            } else {
                goal.chars().take(80).collect()
            }
        });
    let target_agent = input
        .target_agent
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let mut fingerprint = format!(
        "create:{title}:{goal}:{}:{:?}",
        target_agent.as_deref().unwrap_or(""),
        input.related_wiki_links
    );
    if let Some(recipe) = input.recipe.as_ref() {
        fingerprint.push_str(&format!(":recipe={}:{}", recipe.id, recipe.params));
    }
    if !attachment_digests.is_empty() {
        fingerprint.push_str(":att=");
        fingerprint.push_str(&attachment_digests.join(","));
    }

    match lookup_idempotent_job(&state, &orch, idempotency_key.as_deref(), &fingerprint).await {
        Ok(Some(job_json)) => return (StatusCode::OK, Json(job_json)).into_response(),
        Ok(None) => {}
        Err(code) => return error(&request, StatusCode::CONFLICT, code),
    }

    let mut req = CreateTask::new(title, goal);
    req.source = TaskSource::Api;
    req.references = input.related_wiki_links;
    req.recipe = input.recipe.map(|recipe| TaskRecipeRequest {
        id: recipe.id,
        params: recipe.params,
    });
    req.root_agent = target_agent
        .map(|target| crate::services::task_flow::normalize_user_target_agent(&target).to_owned());
    req.input_artifacts = artifact_inputs;

    match orch.tasks().create(req).await {
        Ok(task) => {
            store_idempotent_job(&state, idempotency_key, fingerprint, task.id.clone());
            let detail = orch.tasks().detail(&task.id, &ScopeFilter::Any).await.ok();
            let job_json = project_task_to_admin_job(&task, detail.as_ref());
            (StatusCode::CREATED, Json(job_json)).into_response()
        }
        Err(e) => task_failure(&request, e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::app::admin) struct JobQuery {
    page: Option<u32>,
    page_size: Option<u32>,
    status: Option<String>,
    q: Option<String>,
}

fn parse_status_filter(status: Option<&str>) -> Option<TaskStatus> {
    match status?.trim() {
        "queued" => Some(TaskStatus::Queued),
        "running" | "planning" | "cancelling" => Some(TaskStatus::Running),
        "waiting" => Some(TaskStatus::Waiting),
        "succeeded" | "completed" | "partial_success" => Some(TaskStatus::Completed),
        "failed" => Some(TaskStatus::Failed),
        "cancelled" => Some(TaskStatus::Cancelled),
        "interrupted" => Some(TaskStatus::Interrupted),
        "stopped" => Some(TaskStatus::Stopped),
        _ => None,
    }
}

pub(in crate::app::admin) async fn list(
    State(state): State<AppState>,
    Query(query): Query<JobQuery>,
    request: Request,
) -> Response {
    let page = query.page.unwrap_or(1).max(1);
    let size = query.page_size.unwrap_or(30).clamp(1, 200);
    let Some(orch) = state.background.orchestrator.as_ref() else {
        return Json(serde_json::json!({
            "items": [],
            "total": 0,
            "page": page,
            "page_size": size,
        }))
        .into_response();
    };

    let filter = TaskFilter {
        status: parse_status_filter(query.status.as_deref()),
        query: query.q,
        scope: ScopeFilter::Any,
        limit: Some(size),
        offset: Some(u64::from(page - 1) * u64::from(size)),
        ..Default::default()
    };
    let listed = match orch.tasks().count(&filter).await {
        Ok(total) => page_of_tasks(orch, filter, size as usize)
            .await
            .map(|tasks| (total, tasks)),
        Err(e) => Err(e),
    };

    match listed {
        Ok((total, tasks)) => {
            let mut items: Vec<Value> = Vec::new();
            for task in &tasks {
                let mut item = project_task_to_admin_job(task, None);
                // The task record carries no recipe view; list rows show its progress.
                if orchestrator::is_recipe_root_agent(&task.agent_id)
                    && let Ok(detail) = orch.tasks().detail(&task.id, &ScopeFilter::Any).await
                {
                    item["recipe"] = serde_json::to_value(detail.recipe).unwrap_or(Value::Null);
                }
                items.push(item);
            }
            Json(serde_json::json!({
                "items": items,
                "total": total,
                "page": page,
                "page_size": size,
            }))
            .into_response()
        }
        Err(e) => task_failure(&request, e),
    }
}

pub(in crate::app::admin) async fn get(
    State(state): State<AppState>,
    Path(id): Path<String>,
    request: Request,
) -> Response {
    let orch = match require_orchestrator(&state, &request) {
        Ok(orch) => orch,
        Err(resp) => return resp,
    };
    match orch.tasks().detail(&id, &ScopeFilter::Any).await {
        Ok(detail) => Json(project_job_with_history(&state, &detail.task, Some(&detail)).await)
            .into_response(),
        Err(e) => task_failure(&request, e),
    }
}

pub(in crate::app::admin) async fn delete(
    State(state): State<AppState>,
    Path(id): Path<String>,
    request: Request,
) -> Response {
    let orch = match require_orchestrator(&state, &request) {
        Ok(orch) => orch,
        Err(resp) => return resp,
    };
    match orch.tasks().delete(&id, &ScopeFilter::Any).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => task_failure(&request, e),
    }
}

const MAX_BATCH_DELETE_IDS: usize = 100;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BatchDeleteJobsInput {
    ids: Vec<String>,
}

pub(in crate::app::admin) async fn batch_delete(
    State(state): State<AppState>,
    request: Request,
) -> Response {
    let (request, input): (_, BatchDeleteJobsInput) = match json(request).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    if input.ids.is_empty() || input.ids.len() > MAX_BATCH_DELETE_IDS {
        return error(&request, StatusCode::BAD_REQUEST, "invalid_arguments");
    }
    let mut unique_ids = Vec::with_capacity(input.ids.len());
    for raw_id in input.ids {
        let trimmed = raw_id.trim();
        if trimmed.is_empty() || trimmed.len() > 128 {
            return error(&request, StatusCode::BAD_REQUEST, "invalid_arguments");
        }
        if !unique_ids
            .iter()
            .any(|existing: &String| existing == trimmed)
        {
            unique_ids.push(trimmed.to_owned());
        }
    }
    let orch = match require_orchestrator(&state, &request) {
        Ok(orch) => orch,
        Err(resp) => return resp,
    };
    let mut deleted_ids = Vec::with_capacity(unique_ids.len());
    for id in unique_ids {
        match orch.tasks().delete(&id, &ScopeFilter::Any).await {
            Ok(()) => deleted_ids.push(id),
            Err(e) if e.code() == ErrorCode::NotFound => {}
            Err(e) => return task_failure(&request, e),
        }
    }
    Json(serde_json::json!({
        "deleted": deleted_ids.len(),
        "deleted_ids": deleted_ids,
    }))
    .into_response()
}

pub(in crate::app::admin) async fn cancel(
    State(state): State<AppState>,
    Path(id): Path<String>,
    request: Request,
) -> Response {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Cancel {}
    let (request, _): (_, Cancel) = match json(request).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let orch = match require_orchestrator(&state, &request) {
        Ok(orch) => orch,
        Err(resp) => return resp,
    };
    match orch.tasks().cancel(&id, &ScopeFilter::Any).await {
        Ok(task) => {
            let detail = orch.tasks().detail(&task.id, &ScopeFilter::Any).await.ok();
            Json(project_job_with_history(&state, &task, detail.as_ref()).await).into_response()
        }
        Err(e) => task_failure(&request, e),
    }
}

pub(in crate::app::admin) async fn resume(
    State(state): State<AppState>,
    Path(id): Path<String>,
    request: Request,
) -> Response {
    let orch = match require_orchestrator(&state, &request) {
        Ok(orch) => orch,
        Err(resp) => return resp,
    };
    match orch.tasks().get(&id, &ScopeFilter::Any).await {
        Ok(task) if task.status != orchestrator::TaskStatus::Waiting => {
            return error(&request, StatusCode::CONFLICT, "invalid_state");
        }
        Ok(_) => {}
        Err(e) => return task_failure(&request, e),
    }
    match orch.tasks().resume_waiting(&id, &ScopeFilter::Any).await {
        Ok(task) => {
            let detail = orch.tasks().detail(&task.id, &ScopeFilter::Any).await.ok();
            Json(project_job_with_history(&state, &task, detail.as_ref()).await).into_response()
        }
        Err(e) => task_failure(&request, e),
    }
}

#[derive(Deserialize)]
#[serde(tag = "decision", rename_all = "snake_case")]
enum ResolveInvocationDecision {
    NoEffect {
        evidence: String,
    },
    Completed {
        tool_call_id: String,
        result_text: String,
        evidence: String,
    },
}

#[derive(Deserialize)]
struct ResolveInvocationInput {
    /// Session của subagent khi tool bị kẹt thuộc agent con; bỏ trống là session gốc của Job.
    #[serde(default)]
    session_id: Option<String>,
    #[serde(flatten)]
    decision: ResolveInvocationDecision,
}

/// Đối soát một tool `Mutating` không rõ kết quả rồi cho Job chạy tiếp. Tool không được chạy lại.
pub(in crate::app::admin) async fn resolve_invocation(
    State(state): State<AppState>,
    Path((id, invocation_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let (request, input): (_, ResolveInvocationInput) = match json(request).await {
        Ok(value) => value,
        Err(error) => return error,
    };
    let orch = match require_orchestrator(&state, &request) {
        Ok(orch) => orch,
        Err(resp) => return resp,
    };
    let decision = match input.decision {
        ResolveInvocationDecision::NoEffect { evidence } => {
            StuckToolDecision::NoEffect { evidence }
        }
        ResolveInvocationDecision::Completed {
            tool_call_id,
            result_text,
            evidence,
        } => StuckToolDecision::Completed {
            tool_call_id,
            result_text,
            evidence,
        },
    };
    let resolved = orch
        .tasks()
        .resolve_stuck_tool(
            &id,
            ResolveStuckTool {
                session_id: input.session_id,
                invocation_id,
                operator_id: "admin".to_string(),
                decision,
            },
        )
        .await;
    match resolved {
        Ok(task) => {
            let detail = orch.tasks().detail(&task.id, &ScopeFilter::Any).await.ok();
            Json(project_job_with_history(&state, &task, detail.as_ref()).await).into_response()
        }
        Err(e) => task_failure(&request, e),
    }
}

pub(in crate::app::admin) async fn retry(
    State(state): State<AppState>,
    Path(id): Path<String>,
    request: Request,
) -> Response {
    #[derive(Deserialize)]
    struct Retry {}
    let idempotency_key = match extract_idempotency_key(request.headers()) {
        Ok(v) => v,
        Err(code) => return error(&request, StatusCode::BAD_REQUEST, code),
    };
    let (request, _input): (_, Retry) = match json(request).await {
        Ok(value) => value,
        Err(error) => return error,
    };
    let orch = match require_orchestrator(&state, &request) {
        Ok(orch) => orch,
        Err(resp) => return resp,
    };
    let fingerprint = format!("retry:{id}");
    match lookup_idempotent_job(&state, &orch, idempotency_key.as_deref(), &fingerprint).await {
        Ok(Some(mut job_json)) => {
            job_json["retry_of_job_id"] = serde_json::json!(id);
            return (StatusCode::OK, Json(job_json)).into_response();
        }
        Ok(None) => {}
        Err(code) => return error(&request, StatusCode::CONFLICT, code),
    }
    let original = match orch.tasks().get(&id, &ScopeFilter::Any).await {
        Ok(task) => task,
        Err(e) => return task_failure(&request, e),
    };
    let mut req = CreateTask::new(original.title, original.instructions);
    req.root_agent = Some(original.agent_id);
    req.source = TaskSource::Api;
    req.references = original.references;
    // An auto-flow ingest keeps its key, so the retry counts toward that source's attempts.
    req.dedupe_key = original.dedupe_key;
    match orch.tasks().create(req).await {
        Ok(task) => {
            store_idempotent_job(&state, idempotency_key, fingerprint, task.id.clone());
            let detail = orch.tasks().detail(&task.id, &ScopeFilter::Any).await.ok();
            let mut job_json = project_task_to_admin_job(&task, detail.as_ref());
            job_json["retry_of_job_id"] = serde_json::json!(id);
            (StatusCode::CREATED, Json(job_json)).into_response()
        }
        Err(e) => task_failure(&request, e),
    }
}

#[derive(Deserialize)]
pub(in crate::app::admin) struct FollowupInput {
    pub prompt: String,
}

pub(in crate::app::admin) async fn followup(
    State(state): State<AppState>,
    Path(id): Path<String>,
    request: Request,
) -> Response {
    let (request, input): (_, FollowupInput) = match json(request).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let orch = match require_orchestrator(&state, &request) {
        Ok(orch) => orch,
        Err(resp) => return resp,
    };
    match orch
        .tasks()
        .send_followup(&id, &ScopeFilter::Any, &input.prompt)
        .await
    {
        Ok(followup_view) => (StatusCode::ACCEPTED, Json(followup_view)).into_response(),
        Err(e) => task_failure(&request, e),
    }
}

#[derive(Deserialize)]
pub(in crate::app::admin) struct HistoryQuery {
    agent: Option<String>,
    limit: Option<u32>,
}

pub(in crate::app::admin) async fn history(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<HistoryQuery>,
    request: Request,
) -> Response {
    let orch = match require_orchestrator(&state, &request) {
        Ok(orch) => orch,
        Err(resp) => return resp,
    };
    let page = PageRequest::first(query.limit.unwrap_or(100));
    let history = match query.agent.as_deref() {
        None => {
            orch.tasks()
                .agent_history(&id, &ScopeFilter::Any, page)
                .await
        }
        Some(agent) => {
            let detail = match orch.tasks().detail(&id, &ScopeFilter::Any).await {
                Ok(detail) => detail,
                Err(e) => return task_failure(&request, e),
            };
            let session = detail
                .family
                .as_ref()
                .and_then(|family| family.sessions().find(|s| s.agent_id == agent));
            let Some(session) = session else {
                return error(&request, StatusCode::NOT_FOUND, "not_found");
            };
            let caller = CallerContext::new(
                detail.task.owner_id.as_str(),
                detail.task.workspace_id.as_str(),
            );
            orch.sessions()
                .history(&caller, &session.session_id, page)
                .await
        }
    };
    match history {
        Ok(page) => {
            let items: Vec<Value> = page.items.iter().map(message_json).collect();
            Json(serde_json::json!({ "items": items })).into_response()
        }
        Err(e) => task_failure(&request, e),
    }
}

#[derive(Deserialize)]
pub(in crate::app::admin) struct EventQuery {
    after: Option<i64>,
    limit: Option<u32>,
}

pub(in crate::app::admin) async fn events(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<EventQuery>,
    request: Request,
) -> Response {
    let Some(after) = query.after.or(Some(0)).filter(|n| *n >= 0) else {
        return error(&request, StatusCode::BAD_REQUEST, "invalid_arguments");
    };
    let limit = query.limit.unwrap_or(100).clamp(1, 100);
    let orch = match require_orchestrator(&state, &request) {
        Ok(orch) => orch,
        Err(resp) => return resp,
    };
    match orch.tasks().detail(&id, &ScopeFilter::Any).await {
        Ok(detail) => {
            let mut items = project_task_events(&detail, after, limit);
            if items
                .iter()
                .any(|event| event["event_type"] == "agent_run_finished")
            {
                apply_session_runs_to_events(&mut items, &session_runs(&state, &detail).await);
            }
            Json(serde_json::json!({ "items": items })).into_response()
        }
        Err(e) => task_failure(&request, e),
    }
}

fn task_id_from_event(event: &TaskEvent) -> Option<String> {
    match event {
        TaskEvent::Created { task } | TaskEvent::Terminal { task } => Some(task.id.clone()),
        TaskEvent::Progress { task_id, .. }
        | TaskEvent::Deleted { task_id, .. }
        | TaskEvent::FollowupQueued { task_id, .. } => Some(task_id.clone()),
        TaskEvent::ScheduleTriggered {
            spawned_task_id, ..
        } => Some(spawned_task_id.clone()),
        TaskEvent::Execution { .. } | TaskEvent::ReminderDue { .. } => None,
        _ => None,
    }
}

/// Real-time SSE stream backed by `Tasks::subscribe_all`.
pub(in crate::app::admin) async fn stream(
    State(state): State<AppState>,
    request: Request,
) -> Response {
    use axum::response::sse::{Event, KeepAlive, Sse};
    use std::{convert::Infallible, time::Duration};

    let orch = match require_orchestrator(&state, &request) {
        Ok(orch) => orch,
        Err(resp) => return resp,
    };
    let subscription = orch.tasks().subscribe_all();
    let stopping = state.lifecycle.stopping().clone();

    let messages = futures_util::stream::unfold(
        (subscription, stopping, true),
        |(mut sub, stopping, first)| async move {
            if first {
                return Some((
                    Ok::<Event, Infallible>(Event::default().event("ready").data("{}")),
                    (sub, stopping, false),
                ));
            }
            loop {
                let item = tokio::select! {
                    biased;
                    _ = stopping.cancelled() => return None,
                    item = sub.recv() => item?,
                };
                match item {
                    FeedItem::Task(ev) => {
                        if let Some(job_id) = task_id_from_event(&ev) {
                            return Some((
                                Ok(Event::default()
                                    .event("job_changed")
                                    .data(serde_json::json!({ "job_id": job_id }).to_string())),
                                (sub, stopping, false),
                            ));
                        }
                    }
                    FeedItem::ResyncRequired => {
                        return Some((
                            Ok(Event::default().event("resync_required").data("{}")),
                            (sub, stopping, false),
                        ));
                    }
                    FeedItem::Event(_) => {}
                }
            }
        },
    );

    let mut response = Sse::new(messages)
        .keep_alive(
            KeepAlive::new()
                .interval(Duration::from_secs(15))
                .text("keepalive"),
        )
        .into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}
