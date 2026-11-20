//! External MCP's adapter for the shared asynchronous Tool Call seam.

use super::*;
use std::sync::Arc;

use crate::tools::{
    external_mcp::ExternalMcpError,
    outcome::{ToolOutcome, external_tool_error_class},
};
use tokio_util::sync::CancellationToken;

struct CancellationTelemetry {
    cancellation: Option<CancellationToken>,
    server_key: String,
    telemetry: Arc<dyn crate::telemetry::Telemetry>,
    started: std::time::Instant,
    finished: bool,
}

impl Drop for CancellationTelemetry {
    fn drop(&mut self) {
        if self.finished {
            return;
        }
        if self
            .cancellation
            .as_ref()
            .is_some_and(CancellationToken::is_cancelled)
        {
            self.telemetry.call_cancelled(&self.server_key);
        } else {
            // The shared deadline dropped this future before the client could report its own
            // timeout, so the call is counted here exactly once.
            self.telemetry.call_finished(
                &self.server_key,
                crate::telemetry::CallOutcome::Timeout,
                self.started.elapsed(),
            );
        }
    }
}

impl SessionActor {
    /// Starts the single outbound attempt this External Tool Call is allowed to make.
    ///
    /// There is no retry: a side effect may already have happened remotely before a timeout or a
    /// dropped connection, so a second attempt is not a recovery strategy.
    pub(in super::super) fn dispatch_external_tool(
        &mut self,
        call: ToolCall,
        server: usize,
        tool: usize,
        budget: std::time::Duration,
    ) {
        let arguments = call.arguments.clone();
        let external_mcp = self.external_mcp.clone();
        let Some(server_key) = external_mcp.server_key_at(server).map(str::to_owned) else {
            self.complete_tool_call(
                call,
                ToolOutcome::from(Err(ExternalMcpError::ToolUnavailable)),
            );
            return;
        };
        let Some(telemetry) = external_mcp.telemetry_at(server) else {
            self.complete_tool_call(
                call,
                ToolOutcome::from(Err(ExternalMcpError::ToolUnavailable)),
            );
            return;
        };
        let cancellation = self.turn.as_ref().map(|turn| turn.cancellation.clone());
        let turn_for_log = self
            .turn
            .as_ref()
            .map(|turn| (turn.generation, turn.turn_id));
        let cancellation_telemetry = CancellationTelemetry {
            cancellation,
            server_key: server_key.clone(),
            telemetry,
            started: std::time::Instant::now(),
            finished: false,
        };
        let server_key_for_log = server_key.clone();
        let work = async move {
            let mut _cancellation_telemetry = cancellation_telemetry;
            if let Some((generation, turn_id)) = turn_for_log {
                tracing::info!(
                    event = "external_tool_call_sent",
                    generation,
                    turn_id = turn_id.get(),
                    server_key = %server_key_for_log,
                    "External MCP tool call sent"
                );
            }
            let outcome = external_mcp.call(server, tool, &arguments, budget).await;
            _cancellation_telemetry.finished = true;
            ToolOutcome::from(outcome.as_ref().map_err(|error| *error))
        };
        self.spawn_tool_call(
            call,
            AsyncCallSpec {
                budget,
                origin: CallOrigin::External { server_key },
                unavailable: external_tool_error_class(ExternalMcpError::ToolUnavailable),
                timed_out: external_tool_error_class(ExternalMcpError::ToolTimeout),
            },
            work,
        );
    }
}
