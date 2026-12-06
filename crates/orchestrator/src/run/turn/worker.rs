//! Execution of a committed run.
use crate::feed::Emitter;
use crate::store::{RunRecord, SessionStore};
use crate::types::RunStatus;
use crate::{AgentDefinition, ModelGateway, ModelTool};
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

pub(crate) async fn execute(
    store: SessionStore,
    gateway: Arc<dyn ModelGateway>,
    emitter: Emitter,
    run: RunRecord,
    agent: AgentDefinition,
    cancel: CancellationToken,
    tools: Vec<ModelTool>,
) {
    let system = super::super::prompt::system(&agent.instructions, &[]);
    let request = match super::build_request(&store, &run, &agent, system, tools).await {
        Ok(request) => request,
        Err(error) => {
            tracing::warn!(%error, "could not build model request");
            return;
        }
    };
    let sink = |_event| {};
    match super::gateway::complete(gateway.as_ref(), &request, &cancel, &sink).await {
        Ok(response) if response.tool_calls.is_empty() => {
            let text = crate::strip_thinking_blocks(&response.text);
            if let Ok(Some(_)) = store.complete_run(&run.run_id, &text, None).await {
                emitter
                    .run_terminal(&run.run_id, RunStatus::Completed, None)
                    .await;
            }
        }
        Ok(_) => {
            // Until the tool executor is wired, retain a recoverable run; never discard calls as success.
            if let Ok(true) = store
                .finish_run_without_final(
                    &run.run_id,
                    RunStatus::Interrupted,
                    "TOOL_UNAVAILABLE",
                    "tool dispatch is not yet wired",
                )
                .await
            {
                emitter
                    .run_terminal(
                        &run.run_id,
                        RunStatus::Interrupted,
                        Some("TOOL_UNAVAILABLE"),
                    )
                    .await;
            }
        }
        Err(error) => {
            let status = if cancel.is_cancelled() {
                RunStatus::Interrupted
            } else {
                RunStatus::Failed
            };
            if let Ok(true) = store
                .finish_run_without_final(&run.run_id, status, error.code(), error.message())
                .await
            {
                emitter
                    .run_terminal(&run.run_id, status, Some(error.code()))
                    .await;
            }
        }
    }
}
