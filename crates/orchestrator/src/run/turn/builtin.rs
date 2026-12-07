//! Built-in tools: `skill`, `artifact_read` and `subagent`.
use super::Env;
use crate::run::executor::{
    Settled, ToolLimits, catalog, permissions::Effective, safe_name, validate_args,
};
use crate::run::subagent::{self, Delegation, SUBAGENT_TOOL, SubagentInput};
use crate::store::PendingInvocation;
use crate::{ToolOutcome, ToolScope};
use tokio_util::sync::CancellationToken;

pub(super) const SKILL: &str = "skill";
pub(super) const ARTIFACT_READ: &str = "artifact_read";

pub(super) fn is_builtin(name: &str) -> bool {
    matches!(name, SKILL | ARTIFACT_READ | SUBAGENT_TOOL)
}

pub(super) enum Builtin {
    Settled(Settled),
    /// The parent was cancelled while waiting for a child.
    Cancelled,
}

fn not_allowed() -> Builtin {
    Builtin::Settled(Settled::failure(
        "TOOL_NOT_ALLOWED",
        "tool is not available to this agent",
    ))
}

fn invalid() -> Builtin {
    Builtin::Settled(Settled::failure("INVALID_ARGUMENTS", "invalid arguments"))
}

/// Whether a built-in call is rejected before it starts (no `tool.started`, no side effect).
pub(super) fn rejection(
    env: &Env,
    effective: &Effective,
    invocation: &PendingInvocation,
) -> Option<Settled> {
    if invocation.tool_name != SUBAGENT_TOOL {
        return None;
    }
    if !effective.tools.contains(SUBAGENT_TOOL) {
        let shown = safe_name(&invocation.tool_name);
        return Some(Settled::failure(
            "TOOL_NOT_ALLOWED",
            &format!("tool '{shown}' is not available to this agent"),
        ));
    }
    if effective.child {
        return Some(Settled::failure(
            "DEPTH_LIMIT",
            "subagents cannot delegate further",
        ));
    }
    if !subagent::has_candidates(env, effective.subagents.as_ref()) {
        let shown = safe_name(&invocation.tool_name);
        return Some(Settled::failure(
            "TOOL_UNAVAILABLE",
            &format!("tool '{shown}' is not available"),
        ));
    }
    validate_args(&subagent::input_schema(), &invocation.arguments)
        .err()
        .map(|_| Settled::failure("INVALID_ARGUMENTS", "invalid arguments"))
}

pub(super) async fn run(
    env: &Env,
    effective: &Effective,
    limits: ToolLimits,
    invocation: &PendingInvocation,
    scope: &ToolScope,
    cancel: &CancellationToken,
) -> Builtin {
    let args = &invocation.arguments;
    match invocation.tool_name.as_str() {
        SKILL | ARTIFACT_READ if !effective.tools.contains(invocation.tool_name.as_str()) => {
            not_allowed()
        }
        SKILL => {
            if validate_args(&catalog::skill_definition().input_schema, args).is_err() {
                return invalid();
            }
            let id = args["id"].as_str().unwrap_or_default();
            Builtin::Settled(match env.skills.current().load(&effective.skills, id) {
                Ok(skill) => {
                    let content = crate::skill::render(&skill);
                    Settled {
                        failed: false,
                        model_text: content.clone(),
                        result_json:
                            serde_json::json!({"content":content,"metadata":{"skill_id":skill.id}})
                                .to_string(),
                        error_code: None,
                    }
                }
                Err(error) => Settled::failure(error.code(), &error.message()),
            })
        }
        ARTIFACT_READ => {
            let offset = args.get("offset_bytes").map_or(Some(0), |v| v.as_u64());
            let max = args
                .get("max_bytes")
                .map_or(Some(limits.model_cap_bytes), |v| {
                    v.as_u64()
                        .and_then(|n| usize::try_from(n).ok())
                        .filter(|n| *n > 0)
                        .map(|n| n.min(limits.model_cap_bytes))
                });
            let (Some(offset), Some(max)) = (offset, max) else {
                return invalid();
            };
            if validate_args(&catalog::artifact_read_definition().input_schema, args).is_err() {
                return invalid();
            }
            let id = args["artifact_id"].as_str().unwrap_or_default();
            Builtin::Settled(match env.artifacts.read_model_excerpt(scope, id, offset, max).await {
                Ok((artifact, content, truncated)) => limits.settle(Ok(ToolOutcome {
                    call_id: invocation.tool_call_id.clone(),
                    content,
                    metadata: serde_json::json!({"artifact_id":artifact.id,"name":artifact.name,"mime_type":artifact.mime_type,"size_bytes":artifact.size_bytes,"offset_bytes":offset,"truncated":truncated}),
                })),
                Err(error) => limits.settle(Err(error)),
            })
        }
        SUBAGENT_TOOL => {
            let input = SubagentInput::from_args(args);
            let allowed = effective.subagents.as_ref();
            match subagent::delegate(env, scope, input, allowed, &limits, cancel).await {
                Delegation::Settled(settled) => Builtin::Settled(settled),
                Delegation::Cancelled => Builtin::Cancelled,
            }
        }
        _ => not_allowed(),
    }
}
