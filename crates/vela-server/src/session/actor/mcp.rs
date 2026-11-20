use super::*;
use crate::tools::{
    device_mcp::{
        DeviceCallDelivery, McpIncoming, McpOutgoing, PendingDiscoveryKind, device_outcome,
        log_action_envelope_shape, parse_tools_page, visible_tools,
    },
    outcome::ToolOutcome,
    outcome::{FailureClass, ToolFailure, ToolSource},
};
use std::time::Duration;

impl SessionActor {
    pub(super) fn reap_cancelled_device_calls(&mut self) {
        self.mcp.reap_cancelled_calls();
    }

    pub(super) fn begin_mcp_discovery(&mut self) {
        if !self.mcp.enabled || self.mcp.failed || self.mcp.ready {
            return;
        }
        let Some(id) = self.mcp.next_request_id() else {
            self.mcp.failed = true;
            return;
        };
        self.send_discovery(
            McpOutgoing::Initialize {
                id,
                vision: self.mcp.vision.clone(),
            },
            PendingDiscoveryKind::Initialize,
            self.mcp.discovery_timeout,
        );
    }

    pub(super) fn on_mcp_message(&mut self, incoming: McpIncoming) {
        match self.mcp.on_incoming_call(&incoming) {
            DeviceCallDelivery::Delivered => {
                tracing::info!(
                    event = "mcp_tool_result_received",
                    "Device MCP tool result received"
                );
                return;
            }
            DeviceCallDelivery::LateDiscarded => {
                tracing::info!(
                    event = "async_tool_late_response_discarded",
                    source = "device",
                    "Late Device MCP tool response was discarded"
                );
                return;
            }
            DeviceCallDelivery::NotCall => {}
        }
        let (id, response) = match incoming {
            McpIncoming::Result { id, result } => (id, Ok(result)),
            McpIncoming::Error { id, .. } => (
                id,
                Err(ToolFailure::source(ToolSource::Device, FailureClass::Error)),
            ),
            McpIncoming::Notification { .. } => return,
        };
        let Some(pending) = self.mcp.take_discovery(id) else {
            return;
        };
        match pending.kind {
            PendingDiscoveryKind::Initialize => match response {
                Ok(_) => self.request_tools_page(None),
                Err(_) => self.mcp_discovery_failed(),
            },
            PendingDiscoveryKind::ToolsList => match response
                .map_err(|_| "device_tool_error")
                .and_then(|value| parse_tools_page(&value).ok_or("malformed_tools_list"))
            {
                Ok((tools, cursor)) => {
                    self.mcp.discovered.extend(tools);
                    if let Some(cursor) = cursor {
                        self.request_tools_page(Some(cursor));
                    } else {
                        self.complete_tools_discovery();
                    }
                }
                Err(_) => self.mcp_discovery_failed(),
            },
        }
    }

    fn request_tools_page(&mut self, cursor: Option<String>) {
        let Some(id) = self.mcp.next_request_id() else {
            self.mcp_discovery_failed();
            return;
        };
        self.send_discovery(
            McpOutgoing::ToolsList { id, cursor },
            PendingDiscoveryKind::ToolsList,
            self.mcp.discovery_timeout,
        );
    }

    /// Ends one complete, validated `tools/list` walk successfully.
    fn complete_tools_discovery(&mut self) {
        let discovered = std::mem::take(&mut self.mcp.discovered);
        let Some(visible) = visible_tools(discovered) else {
            self.mcp_discovery_failed();
            return;
        };
        self.mcp.visible = visible;
        self.tool_catalog = self
            .tool_catalog
            .with_device_tools(self.mcp.visible.clone());
        self.mcp.ready = true;
        self.trace_visible_tools();
    }

    fn trace_visible_tools(&self) {
        let tools = self
            .mcp
            .visible
            .iter()
            .map(|tool| format!("{} -> {}", tool.llm_name, tool.original_name))
            .collect::<Vec<_>>();
        tracing::info!(
            event = "mcp_tools_loaded",
            tool_count = tools.len(),
            tools = ?tools,
            "Device MCP tools loaded into the session registry"
        );
    }

    fn mcp_discovery_failed(&mut self) {
        self.mcp.failed = true;
        self.mcp.ready = false;
        self.mcp.visible.clear();
        self.mcp.discovered.clear();
        self.mcp.clear_discovery();
    }

    /// Starts one Device MCP call under the common turn cancellation and deadline owner.
    pub(super) fn dispatch_device_mcp_tool(
        &mut self,
        call: ToolCall,
        tool: crate::tools::device_mcp::LlmVisibleTool,
        budget: Duration,
    ) {
        let (id, outgoing, response) = match self
            .mcp
            .begin_call(tool.original_name, call.arguments.clone())
        {
            Ok(call) => call,
            Err(failure) => {
                self.complete_tool_call(call, ToolOutcome::failure(failure));
                return;
            }
        };
        let Some(text) = encode_device_message(&self.session_id, outgoing) else {
            self.mcp.cancel_call(id);
            self.fail_speech_delivery();
            return;
        };
        if self.send_turn_control(text).is_err() {
            self.mcp.cancel_call(id);
            self.fail_speech_delivery();
            return;
        }
        tracing::info!(event = "mcp_tool_call_sent", "Device MCP tool call sent");

        let max_chars = self.max_tool_result_chars;
        let tool_name = call.name.clone();
        let timeout = self.mcp.call_timeout.min(budget);
        self.spawn_tool_call(
            call,
            tools::async_call::AsyncCallSpec {
                budget: timeout,
                origin: tools::async_call::CallOrigin::Device,
                unavailable: ToolFailure::source(ToolSource::Device, FailureClass::Unavailable)
                    .code(),
                timed_out: ToolFailure::source(ToolSource::Device, FailureClass::Timeout).code(),
            },
            async move {
                match response.await {
                    Ok(Ok(value)) => {
                        log_action_envelope_shape(&value, &tool_name);
                        let outcome = device_outcome(value, max_chars);
                        if let Some(speak) = &outcome.speak {
                            tracing::info!(
                                event = "mcp_action_response_detected",
                                tool = %tool_name,
                                response_chars = speak.chars().count(),
                                "MCP action response detected"
                            );
                        } else {
                            tracing::info!(
                                event = "mcp_action_response_not_detected",
                                tool = %tool_name,
                                "MCP result remains on generic tool-result path"
                            );
                        }
                        outcome
                    }
                    Ok(Err(failure)) => ToolOutcome::failure(failure),
                    Err(_) => ToolOutcome::failure(ToolFailure::source(
                        ToolSource::Device,
                        FailureClass::Unavailable,
                    )),
                }
            },
        );
    }

    fn send_discovery(
        &mut self,
        outgoing: McpOutgoing,
        kind: PendingDiscoveryKind,
        timeout: Duration,
    ) {
        let id = match &outgoing {
            McpOutgoing::Initialize { id, .. } | McpOutgoing::ToolsList { id, .. } => *id,
            McpOutgoing::ToolsCall { .. } => unreachable!("discovery cannot send tools/call"),
        };
        let Some(text) = encode_device_message(&self.session_id, outgoing) else {
            self.mcp_discovery_failed();
            return;
        };
        if self.send_control(text).is_ok() {
            self.mcp.track_discovery(id, kind, timeout);
        } else {
            self.mcp_discovery_failed();
        }
    }

    pub(super) fn expire_mcp_requests(&mut self) {
        let expired = self.mcp.expired_discovery_ids(Instant::now());
        for id in expired {
            if self.mcp.take_discovery(id).is_some() {
                self.mcp_discovery_failed();
            }
        }
    }
}

fn encode_device_message(session_id: &str, outgoing: McpOutgoing) -> Option<String> {
    let payload = serde_json::json!({
        "type": "mcp",
        "session_id": session_id,
        "payload": outgoing.payload(),
    });
    serde_json::to_string(&payload).ok()
}
