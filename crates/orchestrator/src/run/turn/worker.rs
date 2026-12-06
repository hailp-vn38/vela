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
        let mut definitions = catalog::definitions(&tools, &effective);
        if effective.tools.contains("skill") && !skills.available(&effective.skills).is_empty() {
            definitions.push(catalog::skill_definition());
        }
        let request =
            match super::build_request(&store, &run, &agent, system.clone(), definitions).await {
                Ok(request) => request,
                Err(error) => {
                    tracing::warn!(%error, "could not build model request");
                    return;
                }
            };
        let sink = |_event| {};
        let response = super::gateway::complete(gateway.as_ref(), &request, &cancel, &sink).await;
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
                if let Ok(Some(_)) = store.complete_run(&run.run_id, &text, None).await {
                    emitter
                        .run_terminal(&run.run_id, RunStatus::Completed, None)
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
                let status = if cancel.is_cancelled() {
                    RunStatus::Interrupted
                } else {
                    RunStatus::Failed
                };
                terminal(
                    &store,
                    &emitter,
                    &run,
                    status,
                    error.code(),
                    error.message(),
                )
                .await;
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
