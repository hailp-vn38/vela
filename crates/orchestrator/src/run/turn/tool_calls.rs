//! Durable, sequential execution of a model's tool calls.
use super::Env;
use super::builtin::{self, Builtin};
use crate::run::executor::{
    Settled, ToolLimits, catalog,
    dispatch::{self, Dispatch},
    permissions::Effective,
};
use crate::store::{PendingInvocation, RunRecord, StoredToolCall};
use crate::{
    AgentDefinition, CancelSignal, ModelToolCall, OrchestratorError, ToolContext, ToolScope,
};
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

pub(super) enum BatchResult {
    Completed,
    Cancelled,
    Unknown(&'static str),
    RetryLater(String),
    Inactive,
    /// The calls could not be persisted: nothing ran, so the step is safe to repeat.
    StoreUnavailable,
}

/// Persist the assistant message and every call of a response, then run them in order.
pub(super) async fn execute(
    env: &Env,
    run: &RunRecord,
    agent: &AgentDefinition,
    calls: &[ModelToolCall],
    text: &str,
    limits: ToolLimits,
    cancel: &CancellationToken,
) -> Result<BatchResult, OrchestratorError> {
    let calls: Vec<_> = calls
        .iter()
        .map(|c| StoredToolCall {
            id: c.id.clone(),
            name: c.name.clone(),
            arguments: c.arguments.clone(),
            signature: c.signature.clone(),
        })
        .collect();
    let committed =
        crate::store::settle_sql(env.store.commit_tool_calls(&run.run_id, text, &calls)).await;
    let batch = match committed {
        Ok(Some(batch)) => batch,
        Ok(None) => return Ok(BatchResult::Inactive),
        Err(error) => {
            tracing::warn!(%error, "could not persist tool calls");
            return Ok(BatchResult::StoreUnavailable);
        }
    };
    env.emitter
        .committed_run(
            &run.run_id,
            crate::feed::event::MESSAGE_COMMITTED,
            serde_json::json!({
                "message_id": batch.message_id,
                "role": "assistant",
                "final": false,
                "text": env.emitter.feed().redact(text),
                "tool_call_count": batch.invocations.len(),
                "tool_calls": batch.invocations.iter().map(|inv| serde_json::json!({
                    "invocation_id": inv.id,
                    "tool_call_id": inv.tool_call_id,
                    "tool_name": inv.tool_name,
                    "arguments": inv.arguments,
                })).collect::<Vec<_>>(),
            }),
        )
        .await;
    run_pending(env, run, agent, batch.invocations, limits, cancel).await
}

/// Run committed invocations (also those left `requested` by an earlier attempt).
pub(super) async fn run_pending(
    env: &Env,
    run: &RunRecord,
    agent: &AgentDefinition,
    invocations: Vec<PendingInvocation>,
    limits: ToolLimits,
    cancel: &CancellationToken,
) -> Result<BatchResult, OrchestratorError> {
    let effective =
        Effective::resolve(agent, &run.policy).for_session(run.parent_session_id.is_some());
    for invocation in invocations {
        // A tool that settles after the cancel must not let the rest of the batch start.
        if cancel.is_cancelled() {
            return Ok(BatchResult::Cancelled);
        }
        let scope = ToolScope {
            owner_id: run.owner_id.clone(),
            workspace_id: run.workspace_id.clone(),
            session_id: run.session_id.clone(),
            root_session_id: run.root_session_id().to_owned(),
            turn_id: run.turn_id.clone(),
            run_id: run.run_id.clone(),
            agent_id: run.agent_id.clone(),
            invocation_id: invocation.id.clone(),
            tool_call_id: invocation.tool_call_id.clone(),
            allowed_tools: effective.tools.iter().cloned().collect(),
            allowed_skills: effective.skills.iter().cloned().collect(),
        };
        let settled = if builtin::is_builtin(&invocation.tool_name) {
            if let Some(rejected) = builtin::rejection(env, &effective, &invocation) {
                rejected
            } else {
                if !start(env, run, &invocation).await? {
                    return Ok(BatchResult::Inactive);
                }
                match builtin::run(env, &effective, limits, &invocation, &scope, cancel).await {
                    Builtin::Settled(settled) => settled,
                    Builtin::Cancelled => return Ok(BatchResult::Cancelled),
                }
            }
        } else {
            let selected = catalog::validate_host_call(
                &env.tools,
                &effective,
                &invocation.tool_name,
                &invocation.arguments,
            );
            match selected {
                Err(code) => {
                    Settled::failure(code, "tool is not available or arguments are invalid")
                }
                Ok(tool) => {
                    if !start(env, run, &invocation).await? {
                        return Ok(BatchResult::Inactive);
                    }
                    let progress = crate::feed::ProgressSink::new(
                        env.emitter.feed(),
                        &scope,
                        limits.progress_interval,
                    );
                    let progress = Arc::new(move |message: &str, percent: Option<u8>| {
                        progress.send(message, percent)
                    });
                    let context = ToolContext::new(
                        scope,
                        CancelSignal::new(cancel.clone(), env.shutdown.clone()),
                        env.store.clone(),
                        env.artifacts.clone(),
                        Some(progress),
                    );
                    match dispatch::run_host(
                        tool,
                        context,
                        invocation.arguments.clone(),
                        limits,
                        &env.store,
                        &env.artifacts,
                        cancel,
                        &env.shutdown,
                    )
                    .await
                    {
                        Dispatch::Settled(result) => result,
                        Dispatch::Cancelled => return Ok(BatchResult::Cancelled),
                        Dispatch::Unknown(code) => return Ok(BatchResult::Unknown(code)),
                        Dispatch::RetryLater(message) => {
                            return Ok(BatchResult::RetryLater(message));
                        }
                    }
                }
            }
        };
        let settled = crate::store::Settled {
            failed: settled.failed,
            model_text: settled.model_text,
            result_json: settled.result_json,
            error_code: settled.error_code,
        };
        if !crate::store::settle_sql(env.store.settle_invocation(
            &run.run_id,
            &invocation.id,
            &settled,
        ))
        .await?
        {
            return Ok(BatchResult::Inactive);
        }
        let event = if settled.failed {
            "tool.failed"
        } else {
            "tool.completed"
        };
        let mut payload = crate::feed::tool_payload(
            &invocation.id,
            &invocation.tool_call_id,
            &invocation.tool_name,
            &invocation.arguments,
        );
        payload["output"] = serde_json::json!(settled.model_text);
        payload["result"] = serde_json::from_str(&settled.result_json)
            .unwrap_or_else(|_| serde_json::json!({ "content": settled.model_text }));
        payload["error_code"] = serde_json::json!(settled.error_code);
        env.emitter.committed_run(&run.run_id, event, payload).await;
    }
    Ok(BatchResult::Completed)
}

/// Marks an invocation `running` and announces it. `false`: the run is no longer active.
async fn start(
    env: &Env,
    run: &RunRecord,
    invocation: &PendingInvocation,
) -> Result<bool, OrchestratorError> {
    if !crate::store::settle_sql(env.store.begin_invocation(&run.run_id, &invocation.id)).await? {
        return Ok(false);
    }
    env.emitter
        .committed_run(
            &run.run_id,
            "tool.started",
            crate::feed::tool_payload(
                &invocation.id,
                &invocation.tool_call_id,
                &invocation.tool_name,
                &invocation.arguments,
            ),
        )
        .await;
    Ok(true)
}
