//! Execution of a committed run.
use super::super::executor::{ToolLimits, catalog, permissions::Effective};
use super::tool_calls::BatchResult;
use crate::artifact::ArtifactStore;
use crate::feed::Emitter;
use crate::store::{RunRecord, SessionStore};
use crate::types::RunStatus;
use crate::{AgentDefinition, HostTool, ModelGateway};
use std::{collections::BTreeMap, sync::Arc};
use tokio_util::sync::CancellationToken;

#[allow(clippy::too_many_arguments)]
pub(crate) async fn execute(
    store: SessionStore,
    gateway: Arc<dyn ModelGateway>,
    emitter: Emitter,
    run: RunRecord,
    agent: AgentDefinition,
    cancel: CancellationToken,
    shutdown: CancellationToken,
    tools: Arc<BTreeMap<String, Arc<dyn HostTool>>>,
    artifacts: ArtifactStore,
    runtime: crate::RuntimeConfig,
    skills: Arc<crate::skill::SkillManager>,
) {
    emitter
        .committed_run(
            &run.run_id,
            "run.started",
            serde_json::json!({"agent_id":run.agent_id}),
        )
        .await;
    let effective =
        Effective::resolve(&agent, &run.policy).for_session(run.parent_session_id.is_some());
    let system =
        super::super::prompt::system(&agent.instructions, &skills.available(&effective.skills));
    let limits = ToolLimits {
        timeout: runtime.tool_timeout,
        model_cap_bytes: runtime.tool_output_cap_bytes,
        hard_cap_bytes: runtime.tool_result_hard_cap_bytes,
        progress_interval: runtime.progress_min_interval,
        shutdown_grace: runtime.shutdown_grace,
    };
    loop {
        let steps = match store.run_steps(&run.run_id).await {
            Ok(steps) => steps,
            Err(error) => {
                tracing::warn!(%error, "could not read run steps");
                return;
            }
        };
        let capped = agent.steps.is_some_and(|limit| steps >= limit);
        let mut definitions = catalog::definitions(&tools, &effective);
        if effective.tools.contains("skill") && !skills.available(&effective.skills).is_empty() {
            definitions.push(catalog::skill_definition());
        }
        if capped {
            definitions.clear();
        }
        let mut request =
            match super::build_request(&store, &run, &agent, system.clone(), definitions).await {
                Ok(request) => request,
                Err(error) => {
                    tracing::warn!(%error, "could not build model request");
                    return;
                }
            };
        if capped {
            request.messages.push(crate::ModelMessage::text(crate::ModelRole::User, "The step limit for this task has been reached. Tools are no longer available. Reply with text only: summarize the work completed so far and list the remaining work, without calling any tool."));
        }
        let feed = emitter.feed();
        let step_id = uuid::Uuid::new_v4().to_string();
        feed.ephemeral(
            run.root_session_id(),
            &run.session_id,
            Some(&run.run_id),
            "step.started",
            serde_json::json!({"step_id":step_id}),
        );
        let filter = std::sync::Mutex::new(feed.delta_filter());
        let index = std::sync::atomic::AtomicU64::new(0);
        let emit = |text: &str| {
            for part in crate::feed::chunks(text, feed.delta_max_bytes()) {
                feed.ephemeral(run.root_session_id(), &run.session_id, Some(&run.run_id), "text.delta", serde_json::json!({"step_id":step_id,"delta_index":index.fetch_add(1, std::sync::atomic::Ordering::Relaxed),"delta":part}));
            }
        };
        let sink = |event| {
            if let crate::StreamEvent::TextDelta(text) = event {
                let safe = filter.lock().unwrap_or_else(|p| p.into_inner()).push(&text);
                emit(&safe);
            }
        };
        let response = super::gateway::complete(gateway.as_ref(), &request, &cancel, &sink).await;
        let remaining = filter.lock().unwrap_or_else(|p| p.into_inner()).flush();
        emit(&remaining);
        feed.ephemeral(
            run.root_session_id(),
            &run.session_id,
            Some(&run.run_id),
            "step.ended",
            serde_json::json!({"step_id":step_id,"completed":response.is_ok()}),
        );
        if let Ok(ref completed) = response {
            let usage = crate::ModelUsage::or_estimated(completed.usage, &request, completed);
            if let Err(error) = store
                .add_usage(
                    &run.run_id,
                    usage.input_tokens.unwrap_or_default(),
                    usage.output_tokens.unwrap_or_default(),
                )
                .await
            {
                tracing::warn!(%error, "could not record model usage");
                return;
            }
        }
        match response {
            Ok(response) if response.tool_calls.is_empty() => {
                let text = crate::strip_thinking_blocks(&response.text);
                if let Ok(Some(_)) = store
                    .complete_run(
                        &run.run_id,
                        &text,
                        capped.then_some(crate::types::CODE_STEP_LIMIT_REACHED),
                    )
                    .await
                {
                    emitter
                        .run_terminal(
                            &run.run_id,
                            RunStatus::Completed,
                            capped.then_some(crate::types::CODE_STEP_LIMIT_REACHED),
                        )
                        .await;
                }
                return;
            }
            Ok(_response) if capped => {
                let text = "The step limit was reached before the task was finished; no progress summary was produced.";
                if let Ok(Some(_)) = store
                    .complete_run(
                        &run.run_id,
                        text,
                        Some(crate::types::CODE_STEP_LIMIT_REACHED),
                    )
                    .await
                {
                    emitter
                        .run_terminal(
                            &run.run_id,
                            RunStatus::Completed,
                            Some(crate::types::CODE_STEP_LIMIT_REACHED),
                        )
                        .await;
                }
                return;
            }
            Ok(response) => {
                match super::tool_calls::execute(
                    &store,
                    &artifacts,
                    &run,
                    &agent,
                    &tools,
                    &response.tool_calls,
                    &response.text,
                    limits,
                    &cancel,
                    &shutdown,
                    &skills,
                    &emitter,
                )
                .await
                {
                    Ok(BatchResult::Completed) => continue,
                    Ok(BatchResult::Inactive) => return,
                    Ok(BatchResult::Cancelled) => {
                        terminal(
                            &store,
                            &emitter,
                            &run,
                            RunStatus::Interrupted,
                            "SHUTTING_DOWN",
                            "execution cancelled",
                        )
                        .await
                    }
                    Ok(BatchResult::Unknown(code)) => {
                        terminal(
                            &store,
                            &emitter,
                            &run,
                            RunStatus::Interrupted,
                            code,
                            "tool outcome is unknown",
                        )
                        .await
                    }
                    Ok(BatchResult::RetryLater(message)) => {
                        tracing::warn!(%message, "tool retry not yet wired");
                        terminal(
                            &store,
                            &emitter,
                            &run,
                            RunStatus::Interrupted,
                            "TOOL_RETRY_LATER",
                            "retry required",
                        )
                        .await;
                    }
                    Err(error) => tracing::warn!(%error, "failed to commit tool batch"),
                }
                return;
            }
            Err(error) => {
                if cancel.is_cancelled() {
                    terminal(
                        &store,
                        &emitter,
                        &run,
                        RunStatus::Interrupted,
                        "SHUTTING_DOWN",
                        "the run was interrupted by shutdown",
                    )
                    .await;
                } else {
                    gateway_failure(&store, &emitter, &run, error, runtime.max_resume_attempts)
                        .await;
                }
                return;
            }
        }
    }
}
async fn terminal(
    store: &SessionStore,
    emitter: &Emitter,
    run: &RunRecord,
    status: RunStatus,
    code: &str,
    message: &str,
) {
    if let Ok(true) = store
        .finish_run_without_final(&run.run_id, status, code, message)
        .await
    {
        emitter.run_terminal(&run.run_id, status, Some(code)).await;
    }
}

async fn gateway_failure(
    store: &SessionStore,
    emitter: &Emitter,
    run: &RunRecord,
    error: crate::GatewayError,
    max_attempts: u32,
) {
    use crate::model::FailureClass;
    let code = error.code();
    match error.classify() {
        FailureClass::Retryable { .. } | FailureClass::RetryOnceThenSplit => {
            let streak = store
                .attempts_without_progress(&run.session_id, &run.turn_id, run.resume_attempt)
                .await
                .unwrap_or(run.resume_attempt.saturating_add(1));
            if streak > max_attempts {
                terminal(
                    store,
                    emitter,
                    run,
                    RunStatus::Failed,
                    crate::store::CODE_EXHAUSTED,
                    error.message(),
                )
                .await;
                return;
            }
            let backoff = [60_u64, 300, 900, 1800][streak.saturating_sub(1).min(3) as usize];
            let delay = match error.classify() {
                FailureClass::Retryable {
                    retry_after: Some(delay),
                } => delay.as_secs().max(backoff),
                _ => backoff,
            };
            let next = store
                .now_secs()
                .saturating_add(delay.min(i64::MAX as u64) as i64);
            if let Ok(true) = store
                .suspend_run(
                    &run.run_id,
                    RunStatus::WaitingRetry,
                    code,
                    error.message(),
                    code,
                    Some(next),
                )
                .await
            {
                emitter
                    .run_waiting(&run.run_id, RunStatus::WaitingRetry, code, code, Some(next))
                    .await;
            }
        }
        FailureClass::NeedsUser => {
            if let Ok(true) = store
                .suspend_run(
                    &run.run_id,
                    RunStatus::WaitingUser,
                    code,
                    error.message(),
                    code,
                    None,
                )
                .await
            {
                emitter
                    .run_waiting(&run.run_id, RunStatus::WaitingUser, code, code, None)
                    .await;
            }
        }
        FailureClass::Permanent => {
            terminal(
                store,
                emitter,
                run,
                RunStatus::Failed,
                code,
                error.message(),
            )
            .await
        }
        FailureClass::Cancelled => {
            terminal(
                store,
                emitter,
                run,
                RunStatus::Cancelled,
                code,
                error.message(),
            )
            .await
        }
    }
}
