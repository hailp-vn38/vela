//! Turn admission errors and the terminal result of a child into a settled tool result.
use crate::run::executor::{Settled, ToolLimits, truncate_utf8};
use crate::store::ChildAdmitError;
use crate::tool::{ToolError, ToolOutcome};
use crate::types::{AgentResult, RunStatus};
use serde_json::json;

/// Replaces the text when a child completes without a final text.
const EMPTY_TEXT_PLACEHOLDER: &str = "Subagent completed without a text response.";

pub(super) fn admit_failure(error: ChildAdmitError, limits: &ToolLimits) -> Settled {
    let (code, message) = match error {
        ChildAdmitError::NotChild => (
            "SESSION_NOT_CHILD",
            "session_id is not a subagent session of this conversation",
        ),
        ChildAdmitError::Busy => (
            "SESSION_BUSY",
            "that subagent session already has an active run; try again later",
        ),
        ChildAdmitError::Archived => ("SESSION_ARCHIVED", "that subagent session is archived"),
        ChildAdmitError::Blocked => (
            "RECOVERY_BLOCKED",
            "that subagent session has an interrupted tool call that an operator must resolve first",
        ),
        ChildAdmitError::AgentMismatch => (
            "AGENT_MISMATCH",
            "session_id belongs to a different agent; use the agent that created it",
        ),
        ChildAdmitError::DepthLimit => ("DEPTH_LIMIT", "subagents cannot delegate further"),
        ChildAdmitError::RouteUnavailable => (
            "MODEL_UNAVAILABLE",
            "no provider/model is available for the requested agent",
        ),
        ChildAdmitError::ParentUnavailable => {
            ("CHILD_FAILED", "the delegating run is no longer active")
        }
        ChildAdmitError::Store => ("CHILD_FAILED", "could not start the subagent"),
    };
    limits.settle(Err(ToolError {
        code: code.into(),
        message: message.into(),
    }))
}

fn retryable(status: RunStatus, stop_reason: &str) -> bool {
    status != RunStatus::Cancelled
        && !matches!(
            stop_reason,
            "TOOL_OUTCOME_UNKNOWN"
                | "RECOVERY_BLOCKED"
                | "BUDGET_EXHAUSTED"
                | "CONTEXT_LIMIT"
                | "MODEL_NOT_CONFIGURED"
                | "PROVIDER_INVALID_REQUEST"
                | "PROVIDER_AUTH_FAILED"
                | "PROVIDER_CONFIG_CHANGED"
                | "CANCELLED"
                | "CHILD_CANCELLED"
        )
}

/// Child result (terminal or not) as the parent invocation's result.
pub(super) fn settle_result(
    tool_call_id: &str,
    result: AgentResult,
    limits: &ToolLimits,
) -> Settled {
    let sid = &result.session_id;
    if result.status == RunStatus::Completed {
        let text = result.output.as_deref().filter(|t| !t.trim().is_empty());
        let empty_text = text.is_none();
        let output = text.unwrap_or(EMPTY_TEXT_PLACEHOLDER);
        // Completed with a code means a controlled stop (step cap, budget): the remaining work
        // must be visible to the parent instead of looking finished.
        let stop_reason = result.error.as_ref().map(|e| e.code.as_str());
        let stop_attrs = stop_reason
            .map(|code| format!(" incomplete=\"true\" stop_reason=\"{code}\""))
            .unwrap_or_default();
        return limits.settle(Ok(ToolOutcome {
            call_id: tool_call_id.to_owned(),
            content: format!(
                "<subagent sessionID=\"{sid}\" state=\"completed\"{stop_attrs}>\n{output}\n</subagent>"
            ),
            metadata: json!({
                "session_id": sid,
                "child_turn_id": result.turn_id,
                "status": "completed",
                "empty_text": empty_text,
                "stop_reason": stop_reason,
            }),
        }));
    }
    let stop_reason = result
        .error
        .as_ref()
        .map(|e| e.code.trim())
        .filter(|c| !c.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| match result.status {
            RunStatus::Cancelled => "CANCELLED".into(),
            RunStatus::TimedOut => "PROVIDER_TIMEOUT".into(),
            _ => "CHILD_FAILED".into(),
        });
    let retryable = retryable(result.status, &stop_reason);
    let cap = limits.model_cap_bytes;
    let partial = result
        .partial_output
        .as_deref()
        .map(|text| truncate_utf8(text, cap));
    let wrap = |body: &str| {
        format!(
            "<subagent sessionID=\"{sid}\" state=\"failed\" retryable=\"{retryable}\" stop_reason=\"{stop_reason}\">\n{body}\n</subagent>"
        )
    };
    // Cut the body, not the whole string, so the model always sees the closing tag.
    let body_cap = cap.saturating_sub(wrap("").len());
    let model_text = wrap(&truncate_utf8(partial.as_deref().unwrap_or(""), body_cap));
    let result_json = json!({
        "session_id": sid,
        "status": result.status.as_str(),
        "stop_reason": stop_reason,
        "retryable": retryable,
        "partial_result": partial,
    })
    .to_string();
    Settled {
        failed: true,
        model_text,
        result_json,
        error_code: Some(stop_reason),
    }
}
