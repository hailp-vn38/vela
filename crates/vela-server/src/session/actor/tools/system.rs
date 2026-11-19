//! System MCP's adapter for the shared asynchronous Tool Call seam.

use super::*;
use crate::tools::{
    outcome::{FailureClass, ToolFailure, ToolOutcome},
    system_mcp::SessionSystemMcp,
};

impl SessionActor {
    pub(crate) fn with_system_mcp(mut self, system: Option<SessionSystemMcp>) -> Self {
        self.system_mcp = system;
        self.rebuild_tool_catalog();
        self
    }

    pub(in super::super) fn dispatch_system_tool(
        &mut self,
        call: ToolCall,
        mut system: SessionSystemMcp,
        budget: std::time::Duration,
    ) {
        if let Some(turn) = &self.turn {
            system.context.cancellation = turn.cancellation.clone();
        }
        system.context.deadline = tokio::time::Instant::now() + budget;
        let dispatched = call.clone();
        let max_chars = self.max_tool_result_chars;
        let work = async move {
            match system
                .core
                .call_tool(&system.context, &dispatched.name, dispatched.arguments)
                .await
            {
                Ok(value) => ToolOutcome::from_server_json(value, max_chars),
                Err(error) => ToolOutcome::failed(error.to_string()),
            }
        };
        self.spawn_tool_call(
            call,
            AsyncCallSpec {
                budget,
                source: ToolSource::System,
                unavailable: ToolFailure {
                    source: crate::tools::outcome::ToolSource::System,
                    class: FailureClass::Unavailable,
                }
                .code(),
                timed_out: ToolFailure {
                    source: crate::tools::outcome::ToolSource::System,
                    class: FailureClass::Timeout,
                }
                .code(),
            },
            work,
        );
    }
}
