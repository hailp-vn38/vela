//! Durable, sequential execution of a model's host tool calls.
use super::super::executor::{
    Settled, ToolLimits, catalog,
    dispatch::{self, Dispatch},
    permissions::Effective,
};
use crate::artifact::ArtifactStore;
use crate::store::{RunRecord, SessionStore, StoredToolCall};
use crate::{
    AgentDefinition, CancelSignal, HostTool, ModelToolCall, OrchestratorError, ToolContext,
    ToolScope,
};
use std::{collections::BTreeMap, sync::Arc};
use tokio_util::sync::CancellationToken;

pub(super) enum BatchResult {
    Completed,
    Cancelled,
    Unknown(&'static str),
    RetryLater(String),
    Inactive,
}

pub(super) async fn execute(
    store: &SessionStore,
    artifacts: &ArtifactStore,
    run: &RunRecord,
    agent: &AgentDefinition,
    tools: &BTreeMap<String, Arc<dyn HostTool>>,
    calls: &[ModelToolCall],
    text: &str,
    limits: ToolLimits,
    cancel: &CancellationToken,
    shutdown: &CancellationToken,
    skills: &crate::skill::SkillManager,
    emitter: &crate::feed::Emitter,
) -> Result<BatchResult, OrchestratorError> {
    let effective =
        Effective::resolve(agent, &run.policy).for_session(run.parent_session_id.is_some());
    let calls: Vec<_> = calls
        .iter()
        .map(|c| StoredToolCall {
            id: c.id.clone(),
            name: c.name.clone(),
            arguments: c.arguments.clone(),
        })
        .collect();
    let Some(batch) = store.commit_tool_calls(&run.run_id, text, &calls).await? else {
        return Ok(BatchResult::Inactive);
    };
    for invocation in batch.invocations {
        if invocation.tool_name == "artifact_read" {
            if !store.begin_invocation(&run.run_id, &invocation.id).await? {
                return Ok(BatchResult::Inactive);
            }
            emitter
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
            let args = &invocation.arguments;
            let offset = args.get("offset_bytes").map_or(Some(0), |v| v.as_u64());
            let max = args
                .get("max_bytes")
                .map_or(Some(limits.model_cap_bytes), |v| {
                    v.as_u64()
                        .and_then(|n| usize::try_from(n).ok())
                        .filter(|n| *n > 0)
                        .map(|n| n.min(limits.model_cap_bytes))
                });
            let settled = if !effective.tools.contains("artifact_read") {
                Settled::failure("TOOL_NOT_ALLOWED", "tool is not available to this agent")
            } else if super::super::executor::validate_args(
                &catalog::artifact_read_definition().input_schema,
                args,
            )
            .is_err()
                || offset.is_none()
                || max.is_none()
            {
                Settled::failure("INVALID_ARGUMENTS", "invalid arguments")
            } else {
                match artifacts.read_model_excerpt(&scope, args["artifact_id"].as_str().unwrap_or_default(), offset.unwrap(), max.unwrap()).await {
                    Ok((artifact, content, truncated)) => limits.settle(Ok(crate::ToolOutcome { call_id: invocation.tool_call_id.clone(), content, metadata: serde_json::json!({"artifact_id":artifact.id,"name":artifact.name,"mime_type":artifact.mime_type,"size_bytes":artifact.size_bytes,"offset_bytes":offset,"truncated":truncated}) })),
                    Err(error) => limits.settle(Err(error)),
                }
            };
            let settled = crate::store::Settled {
                failed: settled.failed,
                model_text: settled.model_text,
                result_json: settled.result_json,
                error_code: settled.error_code,
            };
            if !store
                .settle_invocation(&run.run_id, &invocation.id, &settled)
                .await?
            {
                return Ok(BatchResult::Inactive);
            }
            let event = if settled.failed {
                "tool.failed"
            } else {
                "tool.completed"
            };
            emitter
                .committed_run(
                    &run.run_id,
                    event,
                    crate::feed::tool_payload(
                        &invocation.id,
                        &invocation.tool_call_id,
                        &invocation.tool_name,
                        &invocation.arguments,
                    ),
                )
                .await;
            continue;
        }
        if invocation.tool_name == "skill" {
            if !store.begin_invocation(&run.run_id, &invocation.id).await? {
                return Ok(BatchResult::Inactive);
            }
            emitter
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
            let settled = if !effective.tools.contains("skill") {
                Settled::failure("TOOL_NOT_ALLOWED", "tool is not available to this agent")
            } else if super::super::executor::validate_args(
                &catalog::skill_definition().input_schema,
                &invocation.arguments,
            )
            .is_err()
            {
                Settled::failure("INVALID_ARGUMENTS", "invalid arguments")
            } else {
                match skills.load(
                    &effective.skills,
                    invocation.arguments["id"].as_str().unwrap_or_default(),
                ) {
                    Ok(skill) => {
                        let content = crate::skill::render(&skill);
                        Settled { failed: false, model_text: content.clone(), result_json: serde_json::json!({"content":content,"metadata":{"skill_id":skill.id}}).to_string(), error_code: None }
                    }
                    Err(error) => Settled::failure(error.code(), &error.message()),
                }
            };
            let settled = crate::store::Settled {
                failed: settled.failed,
                model_text: settled.model_text,
                result_json: settled.result_json,
                error_code: settled.error_code,
            };
            if !store
                .settle_invocation(&run.run_id, &invocation.id, &settled)
                .await?
            {
                return Ok(BatchResult::Inactive);
            }
            let event = if settled.failed {
                "tool.failed"
            } else {
                "tool.completed"
            };
            emitter
                .committed_run(
                    &run.run_id,
                    event,
                    crate::feed::tool_payload(
                        &invocation.id,
                        &invocation.tool_call_id,
                        &invocation.tool_name,
                        &invocation.arguments,
                    ),
                )
                .await;
            continue;
        }
        let selected = catalog::validate_host_call(
            tools,
            &effective,
            &invocation.tool_name,
            &invocation.arguments,
        );
        let settled = match selected {
            Err(code) => Settled::failure(code, "tool is not available or arguments are invalid"),
            Ok(tool) => {
                if !store.begin_invocation(&run.run_id, &invocation.id).await? {
                    return Ok(BatchResult::Inactive);
                }
                emitter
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
                let progress = crate::feed::ProgressSink::new(
                    emitter.feed(),
                    &scope,
                    limits.progress_interval,
                );
                let progress = Arc::new(move |message: &str, percent: Option<u8>| {
                    progress.send(message, percent)
                });
                let context = ToolContext::new(
                    scope,
                    CancelSignal::new(cancel.clone(), shutdown.clone()),
                    store.clone(),
                    artifacts.clone(),
                    Some(progress),
                );
                match dispatch::run_host(
                    tool,
                    context,
                    invocation.arguments,
                    limits,
                    store,
                    artifacts,
                    cancel,
                    shutdown,
                )
                .await
                {
                    Dispatch::Settled(result) => result,
                    Dispatch::Cancelled => return Ok(BatchResult::Cancelled),
                    Dispatch::Unknown(code) => return Ok(BatchResult::Unknown(code)),
                    Dispatch::RetryLater(message) => return Ok(BatchResult::RetryLater(message)),
                }
            }
        };
        let settled = crate::store::Settled {
            failed: settled.failed,
            model_text: settled.model_text,
            result_json: settled.result_json,
            error_code: settled.error_code,
        };
        if !store
            .settle_invocation(&run.run_id, &invocation.id, &settled)
            .await?
        {
            return Ok(BatchResult::Inactive);
        }
        let event = if settled.failed {
            "tool.failed"
        } else {
            "tool.completed"
        };
        emitter.committed_run(&run.run_id, event, serde_json::json!({"invocation_id":invocation.id,"tool_call_id":invocation.tool_call_id,"tool_name":invocation.tool_name})).await;
    }
    Ok(BatchResult::Completed)
}
