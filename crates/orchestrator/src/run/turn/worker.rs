//! Execution of a committed run.
use super::model_step::{self, Spec, Stepped};
use super::terminal::{gateway_failure, stopped, terminal};
use super::tool_calls::{self, BatchResult};
use super::{Env, budget};
use crate::AgentDefinition;
use crate::run::executor::{ToolLimits, catalog, permissions::Effective};
use crate::run::subagent;
use crate::store::RunRecord;
use crate::types::RunStatus;
use tokio_util::sync::CancellationToken;

/// Consecutive failures to persist a step's tool calls before the run is parked.
const MAX_STORE_FAILURES: u32 = 5;

pub(crate) async fn execute(
    env: Env,
    run: RunRecord,
    agent: AgentDefinition,
    cancel: CancellationToken,
) {
    env.emitter
        .committed_run(
            &run.run_id,
            "run.started",
            serde_json::json!({"agent_id":run.agent_id}),
        )
        .await;
    let effective =
        Effective::resolve(&agent, &run.policy).for_session(run.parent_session_id.is_some());
    let system = super::super::prompt::system(
        &agent.instructions,
        &env.skills.current().available(&effective.skills),
    );
    let runtime = &env.runtime;
    let limits = ToolLimits::from_runtime(runtime);
    // An earlier attempt may have left committed calls behind. A call that had started has an
    // unknown outcome and is never replayed; the rest run before the model is called again.
    let mut pending =
        match crate::store::settle_sql(env.store.pending_invocations(&run.run_id)).await {
            Ok(pending) => pending,
            Err(error) => {
                tracing::warn!(%error, "could not read pending invocations");
                return;
            }
        };
    if pending.iter().any(|p| p.started) {
        terminal(
            &env.store,
            &env.emitter,
            &run,
            RunStatus::Interrupted,
            "TOOL_OUTCOME_UNKNOWN",
            "a tool call started but its outcome was not recorded; it was not replayed",
        )
        .await;
        return;
    }
    let mut store_failures = 0_u32;
    loop {
        if !pending.is_empty() {
            let batch = tool_calls::run_pending(
                &env,
                &run,
                &agent,
                std::mem::take(&mut pending),
                limits,
                &cancel,
            )
            .await;
            if !finish_batch(&env, &run, batch).await {
                return;
            }
        }
        if cancel.is_cancelled() {
            stopped(&env.store, &env.emitter, &run, &env.shutdown).await;
            return;
        }
        let steps =
            match crate::store::settle_sql(env.store.turn_steps(&run.session_id, &run.turn_id))
                .await
            {
                Ok(steps) => steps,
                Err(error) => {
                    tracing::warn!(%error, "could not read run steps");
                    return;
                }
            };
        let step_capped = agent.steps.is_some_and(|limit| steps >= limit);
        let budget = match budget::state(&env, &run).await {
            Ok(budget) => budget,
            Err(error) => {
                tracing::warn!(%error, "could not read the run budget");
                return;
            }
        };
        let capped = step_capped || budget.exhausted;
        let mut definitions = catalog::definitions(&env.tools, &effective);
        if effective.tools.contains("skill")
            && !env.skills.current().available(&effective.skills).is_empty()
        {
            definitions.push(catalog::skill_definition());
        }
        if effective.tools.contains("artifact_read") {
            definitions.push(catalog::artifact_read_definition());
        }
        if effective.tools.contains(subagent::SUBAGENT_TOOL) && !effective.child {
            definitions.extend(subagent::definition(&env, effective.subagents.as_ref()));
        }
        let spec = Spec {
            system: &system,
            tools: definitions,
            capped,
            wrap_up: budget.wrap_up,
        };
        let (response, request) = match model_step::step(&env, &run, &agent, &cancel, &spec).await {
            Stepped::Done(response, request) => (response, request),
            Stepped::Unavailable => return,
            Stepped::Failed(error) => {
                if cancel.is_cancelled() {
                    stopped(&env.store, &env.emitter, &run, &env.shutdown).await;
                } else {
                    gateway_failure(
                        &env.store,
                        &env.emitter,
                        &run,
                        error,
                        runtime.max_resume_attempts,
                    )
                    .await;
                    // A user cancel that landed while the run was being parked: `Sessions::cancel`
                    // may have read it as still running and left it to this worker.
                    if cancel.is_cancelled() && !env.shutdown.is_cancelled() {
                        stopped(&env.store, &env.emitter, &run, &env.shutdown).await;
                    }
                }
                return;
            }
        };
        let usage = crate::ModelUsage::or_estimated(response.usage, &request, &response);
        if let Err(error) = crate::store::settle_sql(env.store.add_usage(
            &run.run_id,
            usage.input_tokens.unwrap_or_default(),
            usage.output_tokens.unwrap_or_default(),
        ))
        .await
        {
            tracing::warn!(%error, "could not record model usage");
            return;
        }
        if response.tool_calls.is_empty() || capped {
            // Tool calls past the cap are dropped; an empty reply gets an explicit fallback.
            let text = crate::strip_thinking_blocks(&response.text);
            let text = if capped && text.trim().is_empty() {
                "The step limit was reached before the task was finished; no progress summary was produced."
                    .to_owned()
            } else {
                text
            };
            let code = if budget.exhausted {
                Some(crate::types::CODE_BUDGET_EXHAUSTED)
            } else {
                step_capped.then_some(crate::types::CODE_STEP_LIMIT_REACHED)
            };
            match crate::store::settle_sql(env.store.complete_run(&run.run_id, &text, code)).await {
                Ok(Some(message_id)) => {
                    env.emitter
                        .committed_run(
                            &run.run_id,
                            crate::feed::event::MESSAGE_COMMITTED,
                            serde_json::json!({
                                "message_id": message_id,
                                "role": "assistant",
                                "final": true,
                                "text": env.emitter.feed().redact(&text),
                            }),
                        )
                        .await;
                    env.emitter
                        .run_terminal(&run.run_id, RunStatus::Completed, code)
                        .await;
                }
                Ok(None) => {}
                Err(error) => {
                    // Do not leave the run half-finished: try to record it as failed.
                    tracing::warn!(%error, "could not commit the final message");
                    terminal(
                        &env.store,
                        &env.emitter,
                        &run,
                        RunStatus::Failed,
                        "INTERNAL",
                        "the final message could not be committed",
                    )
                    .await;
                }
            }
            return;
        }
        let batch = tool_calls::execute(
            &env,
            &run,
            &agent,
            &response.tool_calls,
            &response.text,
            limits,
            &cancel,
        )
        .await;
        if matches!(batch, Ok(BatchResult::StoreUnavailable)) {
            store_failures += 1;
            if store_failures >= MAX_STORE_FAILURES {
                terminal(
                    &env.store,
                    &env.emitter,
                    &run,
                    RunStatus::Interrupted,
                    crate::store::CODE_STORE_UNAVAILABLE,
                    "the store kept failing; the run resumes at the next startup",
                )
                .await;
                return;
            }
            tokio::select! {
                () = cancel.cancelled() => {}
                () = tokio::time::sleep(runtime.supervisor_sweep) => {}
            }
            continue;
        }
        store_failures = 0;
        if !finish_batch(&env, &run, batch).await {
            return;
        }
    }
}

/// Applies the outcome of a tool batch; `true` when the run should go on to its next step.
async fn finish_batch(
    env: &Env,
    run: &RunRecord,
    batch: Result<BatchResult, crate::OrchestratorError>,
) -> bool {
    match batch {
        Ok(BatchResult::Completed) => return true,
        Ok(BatchResult::Inactive | BatchResult::StoreUnavailable) => {}
        Ok(BatchResult::Cancelled) => stopped(&env.store, &env.emitter, run, &env.shutdown).await,
        Ok(BatchResult::Unknown(code)) => {
            terminal(
                &env.store,
                &env.emitter,
                run,
                RunStatus::Interrupted,
                code,
                "tool outcome is unknown",
            )
            .await
        }
        Ok(BatchResult::RetryLater(_message)) => {
            gateway_failure(
                &env.store,
                &env.emitter,
                run,
                crate::GatewayError::Provider,
                env.runtime.max_resume_attempts,
            )
            .await
        }
        Err(error) => {
            // The tool may have run without its result being committed: never replay it.
            tracing::warn!(%error, "failed to commit tool batch");
            terminal(
                &env.store,
                &env.emitter,
                run,
                RunStatus::Interrupted,
                "TOOL_OUTCOME_UNKNOWN",
                "the tool outcome could not be confirmed; it was not replayed",
            )
            .await
        }
    }
    false
}
