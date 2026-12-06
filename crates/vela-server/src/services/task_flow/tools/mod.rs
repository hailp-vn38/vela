//! Server-owned `HostTool`s (moved out of `orchestrator_flow_rs`).

use orchestrator_agent_rs::{ToolContext, ToolError, ToolOutcome};
use serde_json::Value;

pub(crate) mod media;

pub(crate) fn host_tool_err(code: &str, msg: impl Into<String>) -> ToolError {
    ToolError {
        code: code.into(),
        message: msg.into(),
    }
}

pub(crate) fn host_tool_outcome(
    ctx: &ToolContext,
    content: String,
    metadata: Value,
) -> ToolOutcome {
    ToolOutcome {
        call_id: ctx.scope().tool_call_id.clone(),
        content,
        metadata,
    }
}
