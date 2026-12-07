//! Dispatch of a `video_create` call against the durable `tool_operations` journal:
//! decide submit / resume / download (or replay a finished operation) and run the backend.

use std::sync::Arc;

use orchestrator::{
    CODE_TOOL_RETRY_LATER, CancelReason, OperationUpdate, ToolContext, ToolError, ToolOperation,
    ToolOperationStatus, ToolOutcome,
};
use serde_json::{Value, json};

use super::backend::VideoGeneratorBackend;
use super::journal::{VideoOperationJournal, journal_outcome_unknown, operation_can_resume_later};
use crate::services::task_flow::tools::media::types::{
    GeneratedVideoPayload, MediaCallContext, SubmittingReconciliation, VideoGenerationRequest,
    VideoProviderConstraints,
};
use crate::services::task_flow::tools::{host_tool_err, host_tool_outcome};

pub(super) enum DispatchAction {
    Submit(Option<ToolOperation>),
    Resume(ToolOperation),
    Download(ToolOperation),
}

/// Either an already-committed result to replay or the action to run against the backend.
#[allow(clippy::large_enum_variant)]
pub(super) enum Resolved {
    Replay(ToolOutcome),
    Dispatch(DispatchAction),
}

/// Reads the operation journal and decides what this call has to do.
pub(super) async fn resolve_action(
    ctx: &ToolContext,
    backend: &dyn VideoGeneratorBackend,
    req: &VideoGenerationRequest,
    constraints: &VideoProviderConstraints,
    request_json_str: String,
) -> Result<Resolved, ToolError> {
    let duration_secs = req.duration_secs;
    let has_op_store = ctx.operation().is_available();
    let existing_op = if has_op_store {
        ctx.operation()
            .current()
            .await
            .map_err(journal_outcome_unknown)?
    } else {
        None
    };

    let action = if !has_op_store {
        DispatchAction::Submit(None)
    } else {
        match existing_op {
            None => {
                let extra_batches = duration_secs.max(1).div_ceil(60).saturating_sub(1);
                let deadline_at = ctx
                    .operation()
                    .now_secs()
                    .saturating_add(900 + 800 * i64::from(extra_batches));
                let mut op = ctx
                    .operation()
                    .begin(deadline_at, &constraints.provider_label)
                    .await?;
                ctx.operation()
                    .advance(OperationUpdate {
                        request_json: Some(request_json_str.clone()),
                        ..Default::default()
                    })
                    .await
                    .map_err(journal_outcome_unknown)?;
                op.request_json = Some(request_json_str);
                DispatchAction::Submit(Some(op))
            }
            Some(op) => match op.status {
                ToolOperationStatus::Committed => {
                    let saved: Value = op
                        .result_json
                        .as_deref()
                        .and_then(|s| serde_json::from_str(s).ok())
                        .unwrap_or_else(|| json!({}));
                    let content = saved
                        .get("content")
                        .and_then(Value::as_str)
                        .unwrap_or("Created video artifact")
                        .to_string();
                    let metadata = saved.get("metadata").cloned().unwrap_or(Value::Null);
                    return Ok(Resolved::Replay(host_tool_outcome(ctx, content, metadata)));
                }
                ToolOperationStatus::Failed
                | ToolOperationStatus::Expired
                | ToolOperationStatus::Cancelled => {
                    let saved: Value = op
                        .result_json
                        .as_deref()
                        .and_then(|s| serde_json::from_str(s).ok())
                        .unwrap_or_else(|| json!({}));
                    let default_code = match op.status {
                        ToolOperationStatus::Cancelled => "CANCELLED",
                        ToolOperationStatus::Expired => "VIDEO_GENERATION_TIMEOUT",
                        _ => "VIDEO_GENERATION_FAILED",
                    };
                    let code = saved
                        .get("code")
                        .and_then(Value::as_str)
                        .unwrap_or(default_code);
                    let message = saved
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("video operation did not complete");
                    return Err(host_tool_err(code, message));
                }
                ToolOperationStatus::Submitting => {
                    let probe_ctx = MediaCallContext {
                        cancel: ctx.cancel_signal().clone(),
                        operation: Some(op.clone()),
                        journal: Some(Arc::new(ctx.clone())),
                    };
                    let Some(before) = op.user_turns_before else {
                        return Err(host_tool_err(
                            "TOOL_OUTCOME_UNKNOWN",
                            "in-flight video submission has no recorded user_turns_before",
                        ));
                    };
                    match backend.reconcile_submitting(req, &op, &probe_ctx).await {
                        SubmittingReconciliation::RemoteUserTurns(actual) if actual > before => {
                            let mut running_op = op;
                            ctx.operation()
                                .advance(OperationUpdate {
                                    status: Some(ToolOperationStatus::Running),
                                    ..Default::default()
                                })
                                .await
                                .map_err(journal_outcome_unknown)?;
                            running_op.status = ToolOperationStatus::Running;
                            DispatchAction::Resume(running_op)
                        }
                        SubmittingReconciliation::RemoteUserTurns(actual) if actual == before => {
                            DispatchAction::Submit(Some(op))
                        }
                        _ => {
                            return Err(host_tool_err(
                                "TOOL_OUTCOME_UNKNOWN",
                                "could not reconcile in-flight video submission after restart",
                            ));
                        }
                    }
                }
                ToolOperationStatus::Running => DispatchAction::Resume(op),
                ToolOperationStatus::Downloading => DispatchAction::Download(op),
            },
        }
    };
    Ok(Resolved::Dispatch(action))
}

/// Runs the backend for `action`, recording failures / cancellation in the journal.
pub(super) async fn run_backend(
    ctx: &ToolContext,
    backend: &dyn VideoGeneratorBackend,
    req: &VideoGenerationRequest,
    action: &DispatchAction,
) -> Result<GeneratedVideoPayload, ToolError> {
    let has_op_store = ctx.operation().is_available();
    let op_for_ctx = match action {
        DispatchAction::Submit(op) => op.clone(),
        DispatchAction::Resume(op) | DispatchAction::Download(op) => Some(op.clone()),
    };
    let call_ctx = MediaCallContext {
        cancel: ctx.cancel_signal().clone(),
        operation: op_for_ctx,
        journal: has_op_store.then(|| Arc::new(ctx.clone()) as Arc<dyn VideoOperationJournal>),
    };
    let backend_fut = async {
        match action {
            DispatchAction::Submit(_) => backend.generate_video(req, &call_ctx).await,
            DispatchAction::Resume(op) => backend.resume_video(req, op, &call_ctx).await,
            DispatchAction::Download(op) => backend.download_video(req, op, &call_ctx).await,
        }
    };
    let generated = tokio::select! {
        result = backend_fut => {
            match result {
                Ok(payload) => payload,
                Err(e) => {
                    let shutting_down = ctx.cancel_reason()
                        == Some(CancelReason::Shutdown);
                    if has_op_store && e.retryable && e.code != "VIDEO_GENERATION_TIMEOUT" {
                        let current = ctx
                            .operation()
                            .current()
                            .await
                            .map_err(journal_outcome_unknown)?;
                        if current.as_ref().is_some_and(operation_can_resume_later) {
                            return Err(host_tool_err(
                                CODE_TOOL_RETRY_LATER,
                                format!("{}: {}", e.code, e.message),
                            ));
                        }
                    }
                    if has_op_store && e.code != "TOOL_OUTCOME_UNKNOWN"
                        && !(shutting_down && e.code == "CANCELLED") {
                        let status = if e.code == "VIDEO_GENERATION_TIMEOUT" {
                            ToolOperationStatus::Expired
                        } else if e.code == "CANCELLED" {
                            ToolOperationStatus::Cancelled
                        } else {
                            ToolOperationStatus::Failed
                        };
                        ctx.operation()
                            .advance(OperationUpdate {
                                status: Some(status),
                                result_json: Some(
                                    json!({ "code": e.code, "message": e.message }).to_string(),
                                ),
                                ..Default::default()
                            })
                            .await
                            .map_err(journal_outcome_unknown)?;
                    }
                    return Err(host_tool_err(&e.code, e.message));
                }
            }
        }
        () = ctx.cancel_token().cancelled() => {
            if has_op_store
                && ctx.cancel_reason() != Some(CancelReason::Shutdown)
            {
                // Người dùng đã hủy nên vẫn trả CANCELLED; sweep dọn operation còn mở sau đó.
                if let Err(err) = ctx
                    .operation()
                    .advance(OperationUpdate {
                        status: Some(ToolOperationStatus::Cancelled),
                        result_json: Some(
                            json!({
                                "code": "CANCELLED",
                                "message": "video generation was cancelled before the provider finished"
                            })
                            .to_string(),
                        ),
                        ..Default::default()
                    })
                    .await
                {
                    tracing::warn!(code = %err.code, "could not record the cancelled video operation");
                }
            }
            return Err(host_tool_err(
                "CANCELLED",
                "video generation was cancelled before the provider finished",
            ));
        }
    };
    Ok(generated)
}
