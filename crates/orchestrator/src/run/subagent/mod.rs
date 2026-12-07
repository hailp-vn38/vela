//! Foreground delegation: a parent run admits a child turn and waits for its result.
//!
//! Admission (ownership check + child input + child run claim + link to the parent invocation)
//! is one store transaction, idempotent per `tool_invocations.id`. The child does not run here:
//! the supervisor spawns it like any other `running` claim. The parent only waits for the
//! persisted `child_turn_id` to reach a terminal state; there is no total deadline for a child.
mod input;
mod outcome;
#[cfg(test)]
mod tests;

use super::executor::{Settled, ToolLimits};
use super::recovery::route_of;
use super::turn::Env;
use crate::store::{ChildAdmission, ChildTarget};
use crate::types::RunStatus;
use crate::{AgentMode, ModelTool, ToolScope};
use std::{collections::BTreeSet, time::Duration};
use tokio_util::sync::CancellationToken;

pub(crate) use input::{SubagentInput, input_schema};

pub(crate) const SUBAGENT_TOOL: &str = "subagent";
/// Fallback re-read while waiting; the main path wakes on the child's committed events.
const FALLBACK_POLL: Duration = Duration::from_secs(2);
const MAX_POLL_ERRORS: u32 = 5;

pub(crate) enum Delegation {
    Settled(Settled),
    /// The parent was cancelled while admitting or waiting: there is no result to record.
    Cancelled,
}

fn delegable(env: &Env, allowed: Option<&BTreeSet<String>>) -> Vec<crate::AgentDefinition> {
    env.agents
        .list()
        .into_iter()
        .filter(|a| a.mode != AgentMode::Primary)
        .filter(|a| allowed.is_none_or(|set| set.contains(&a.id)))
        .collect()
}

/// The tool definition sent to the model, or `None` when no agent can be a child.
pub(crate) fn definition(env: &Env, allowed: Option<&BTreeSet<String>>) -> Option<ModelTool> {
    let mut agents = delegable(env, allowed);
    if agents.is_empty() {
        return None;
    }
    agents.sort_by(|a, b| a.id.cmp(&b.id));
    let mut description = String::from(
        "Delegate a self-contained task to a specialist subagent and wait for its final \
         text. The reply carries a session_id; pass it back as session_id with the same \
         agent to continue that subagent's conversation. Evaluate the reply yourself: the \
         subagent being completed does not mean the task is done correctly. Available \
         agents:",
    );
    for a in agents {
        description.push_str(&format!("\n- {}: {}", a.id, a.description.trim()));
    }
    Some(ModelTool {
        name: SUBAGENT_TOOL.to_owned(),
        description,
        input_schema: input_schema(),
    })
}

pub(crate) fn has_candidates(env: &Env, allowed: Option<&BTreeSet<String>>) -> bool {
    !delegable(env, allowed).is_empty()
}

/// Admit the child turn, then wait for that exact turn. Policy errors become tool errors and
/// create no child. Calling again with the same `scope.invocation_id` never submits twice.
pub(crate) async fn delegate(
    env: &Env,
    scope: &ToolScope,
    input: SubagentInput,
    allowed: Option<&BTreeSet<String>>,
    limits: &ToolLimits,
    cancel: &CancellationToken,
) -> Delegation {
    if cancel.is_cancelled() {
        return Delegation::Cancelled;
    }
    let fail = |code: &str, message: &str| {
        Delegation::Settled(limits.settle(Err(crate::ToolError {
            code: code.into(),
            message: message.into(),
        })))
    };
    let Some(agent) = env.agents.get(&input.agent) else {
        return fail("AGENT_NOT_FOUND", "the requested agent does not exist");
    };
    if agent.mode == AgentMode::Primary {
        return fail(
            "MODE_DENIED",
            "the requested agent cannot be used as a subagent",
        );
    }
    if allowed.is_some_and(|set| !set.contains(&input.agent)) {
        return fail(
            "MODE_DENIED",
            "the requested agent is not allowed as a subagent for this caller",
        );
    }
    if input.prompt.trim().is_empty() {
        return fail("INVALID_ARGUMENTS", "prompt must not be empty");
    }
    let target = match &input.session_id {
        None => ChildTarget::New {
            agent_id: &input.agent,
        },
        Some(session_id) => ChildTarget::Resume {
            session_id,
            agent_id: &input.agent,
        },
    };
    let admitted = crate::store::settle_sql(env.store.admit_child_turn(
        &scope.invocation_id,
        target,
        &input.prompt,
        |agent_id| route_of(&env.agents, env.gateway.as_ref(), agent_id),
    ))
    .await;
    let admission = match admitted {
        Ok(admission) => admission,
        Err(error) => return Delegation::Settled(outcome::admit_failure(error, limits)),
    };
    tracing::debug!(
        description = %input.description,
        child_session_id = %admission.session_id,
        child_turn_id = %admission.turn_id,
        created = admission.created,
        "child turn admitted"
    );
    if admission.created {
        env.wake_supervisor();
        env.emitter
            .committed_session(
                &scope.session_id,
                Some(&scope.run_id),
                crate::feed::event::SESSION_CHANGED,
                serde_json::json!({
                    "reason": "child_created",
                    "child_session_id": admission.session_id,
                    "tool_call_id": scope.tool_call_id,
                }),
            )
            .await;
    }
    await_child(env, scope, &admission, limits, cancel).await
}

async fn await_child(
    env: &Env,
    scope: &ToolScope,
    admission: &ChildAdmission,
    limits: &ToolLimits,
    cancel: &CancellationToken,
) -> Delegation {
    let mut rx = env.emitter.feed().subscribe_raw();
    let mut rx_open = true;
    let mut errors = 0;
    let result = loop {
        if cancel.is_cancelled() {
            return Delegation::Cancelled;
        }
        match crate::store::settle_sql(
            env.store
                .load_result(&admission.session_id, &admission.turn_id),
        )
        .await
        {
            Ok(r) if r.status.is_terminal() => break r,
            Ok(_) => errors = 0,
            Err(_) => {
                errors += 1;
                if errors >= MAX_POLL_ERRORS {
                    return Delegation::Settled(limits.settle(Err(crate::ToolError {
                        code: "CHILD_FAILED".into(),
                        message: format!(
                            "could not read the state of subagent session {}; it may still be \
                             running and can be resumed with session_id",
                            admission.session_id
                        ),
                    })));
                }
            }
        }
        let wait = if errors > 0 || !rx_open {
            Duration::from_millis(50)
        } else {
            FALLBACK_POLL
        };
        let sleep = tokio::time::sleep(wait);
        tokio::pin!(sleep);
        loop {
            tokio::select! {
                biased;
                () = cancel.cancelled() => return Delegation::Cancelled,
                item = rx.recv(), if rx_open => match item {
                    Ok(ev) if ev.session_id == admission.session_id && ev.state_revision.is_some() => break,
                    Ok(_) => continue,
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => break,
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                        rx_open = false;
                        break;
                    }
                },
                () = &mut sleep => break,
            }
        }
    };
    if cancel.is_cancelled() && result.status != RunStatus::Completed {
        // The child stopped because of the shared shutdown: the parent is interrupted too and
        // records no made-up result.
        return Delegation::Cancelled;
    }
    Delegation::Settled(outcome::settle_result(&scope.tool_call_id, result, limits))
}
