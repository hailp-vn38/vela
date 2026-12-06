//! Execution of a committed run.
use super::super::executor::{ToolLimits, catalog, permissions::Effective};
use super::terminal::{gateway_failure, terminal};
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
            return;
        }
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
        if effective.tools.contains("artifact_read") {
            definitions.push(catalog::artifact_read_definition());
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
        let response = super::model_call::call(
            &super::model_call::StepEnv {
                store: &store,
                gateway: gateway.as_ref(),
                emitter: &emitter,
                run: &run,
                cancel: &cancel,
            },
            &request,
        )
        .await;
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
                    Ok(BatchResult::RetryLater(_message)) => {
                        gateway_failure(
                            &store,
                            &emitter,
                            &run,
                            crate::GatewayError::Provider,
                            runtime.max_resume_attempts,
                        )
                        .await;
                    }
                    Err(error) => {
                        // The tool may have run without its result being committed: never replay it.
                        tracing::warn!(%error, "failed to commit tool batch");
                        terminal(
                            &store,
                            &emitter,
                            &run,
                            RunStatus::Interrupted,
                            "TOOL_OUTCOME_UNKNOWN",
                            "the tool outcome could not be confirmed; it was not replayed",
                        )
                        .await
                    }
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
