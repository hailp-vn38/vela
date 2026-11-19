//! Adapter from admitted server hosts into the shared asynchronous Tool Call seam.

use super::*;
use crate::tools::{
    host::HostRoute,
    outcome::{FailureClass, ToolFailure, ToolOutcome, ToolSource},
};
use std::time::Duration;

impl SessionActor {
    pub(crate) fn with_system_mcp(mut self, system: Option<HostRoute>) -> Self {
        self.system_mcp = system;
        self.rebuild_tool_catalog();
        self
    }

    pub(in super::super) fn dispatch_host_tool(
        &mut self,
        call: ToolCall,
        route: HostRoute,
        budget: Duration,
    ) {
        let budget = route.budget_cap.map_or(budget, |cap| budget.min(cap));
        let mut context = route.context.clone();
        if let Some(turn) = &self.turn {
            context.cancellation = turn.cancellation.clone();
        }
        context.deadline = tokio::time::Instant::now() + budget;

        let host = std::sync::Arc::clone(&route.host);
        let source = route.source;
        let max_result_chars = route.max_result_chars;
        let dispatched = call.clone();
        let work = async move {
            match host
                .call_tool(&context, &dispatched.name, dispatched.arguments)
                .await
            {
                Ok(value) => ToolOutcome::from_server_json(value, max_result_chars),
                Err(failure) => ToolOutcome::failure(failure),
            }
        };
        let unavailable = ToolFailure::source(source, FailureClass::Unavailable).code();
        let timed_out = ToolFailure::source(source, FailureClass::Timeout).code();
        let async_source = match source {
            ToolSource::System => AsyncCallSpecSource::System,
            other => AsyncCallSpecSource::Host(other),
        };
        self.spawn_tool_call(
            call,
            AsyncCallSpec {
                budget,
                source: async_source,
                unavailable,
                timed_out,
            },
            work,
        );
    }
}

use super::async_call::{AsyncCallSpec, ToolSource as AsyncCallSpecSource};
