//! Session-owned request correlation for Device MCP.

use std::{collections::HashMap, time::Instant};

use serde_json::Value;
use tokio::sync::oneshot;

use crate::tools::outcome::{FailureClass, ToolFailure, ToolSource};

use super::wire::{
    DiscoveredTool, LlmVisibleTool, McpIncoming, McpOutgoing, McpRequestId, VisionCapability,
};

pub(crate) type DeviceReply = Result<Value, ToolFailure>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PendingDiscoveryKind {
    Initialize,
    ToolsList,
}

pub(crate) struct PendingDiscovery {
    pub(crate) deadline: Instant,
    pub(crate) kind: PendingDiscoveryKind,
}

/// Device MCP's session state and transport-independent request correlator.
///
/// Tool-call response receivers are owned by `spawn_tool_call`; dropping that future on timeout
/// or cancellation makes the sender closed. A later response removes and drops that sender, so it
/// cannot revive the turn.
pub(crate) struct DeviceMcpLink {
    pub(crate) enabled: bool,
    pub(crate) ready: bool,
    pub(crate) failed: bool,
    next_request_id: u64,
    pub(crate) result_delivery: crate::config::McpResultDelivery,
    pub(crate) tool_delivery: HashMap<String, crate::config::McpResultDelivery>,
    pub(crate) call_timeout: std::time::Duration,
    pub(crate) discovery_timeout: std::time::Duration,
    pub(crate) discovered: Vec<DiscoveredTool>,
    pub(crate) visible: Vec<LlmVisibleTool>,
    pending_discovery: HashMap<McpRequestId, PendingDiscovery>,
    calls: HashMap<McpRequestId, oneshot::Sender<DeviceReply>>,
    pub(crate) vision: Option<VisionCapability>,
}

impl Default for DeviceMcpLink {
    fn default() -> Self {
        Self {
            enabled: false,
            ready: false,
            failed: false,
            next_request_id: 0,
            result_delivery: Default::default(),
            tool_delivery: HashMap::new(),
            call_timeout: Default::default(),
            discovery_timeout: Default::default(),
            discovered: Vec::new(),
            visible: Vec::new(),
            pending_discovery: HashMap::new(),
            calls: HashMap::new(),
            vision: None,
        }
    }
}

impl DeviceMcpLink {
    pub(crate) fn next_request_id(&mut self) -> Option<McpRequestId> {
        let next = self.next_request_id.checked_add(1)?;
        self.next_request_id = next;
        Some(McpRequestId(next))
    }

    pub(crate) fn track_discovery(
        &mut self,
        id: McpRequestId,
        kind: PendingDiscoveryKind,
        timeout: std::time::Duration,
    ) {
        self.pending_discovery.insert(
            id,
            PendingDiscovery {
                deadline: Instant::now() + timeout,
                kind,
            },
        );
    }

    pub(crate) fn take_discovery(&mut self, id: McpRequestId) -> Option<PendingDiscovery> {
        self.pending_discovery.remove(&id)
    }

    pub(crate) fn clear_discovery(&mut self) {
        self.pending_discovery.clear();
    }

    pub(crate) fn expired_discovery_ids(&self, now: Instant) -> Vec<McpRequestId> {
        self.pending_discovery
            .iter()
            .filter_map(|(id, request)| (request.deadline <= now).then_some(*id))
            .collect()
    }

    /// Begin exactly one outbound call and return the receiver consumed by the async-call owner.
    pub(crate) fn begin_call(
        &mut self,
        name: String,
        arguments: Value,
    ) -> Result<(McpRequestId, McpOutgoing, oneshot::Receiver<DeviceReply>), ToolFailure> {
        self.discard_closed_call_senders();
        if !self.ready {
            return Err(ToolFailure::source(
                ToolSource::Device,
                FailureClass::Unavailable,
            ));
        }
        let Some(arguments) = arguments.as_object().cloned() else {
            return Err(ToolFailure::common(
                crate::tools::outcome::CommonFailure::InvalidArguments,
            ));
        };
        let id = self
            .next_request_id()
            .ok_or_else(|| ToolFailure::source(ToolSource::Device, FailureClass::Unavailable))?;
        let (sender, receiver) = oneshot::channel();
        self.calls.insert(id, sender);
        Ok((
            id,
            McpOutgoing::ToolsCall {
                id,
                name,
                arguments,
            },
            receiver,
        ))
    }

    pub(crate) fn cancel_call(&mut self, id: McpRequestId) {
        self.calls.remove(&id);
    }

    /// Deliver a correlated tool response. Unknown ids belong to discovery or an expired call.
    /// Closed receivers are intentionally ignored.
    pub(crate) fn on_incoming_call(&mut self, incoming: &McpIncoming) -> bool {
        let id = match incoming {
            McpIncoming::Result { id, .. } | McpIncoming::Error { id, .. } => *id,
            McpIncoming::Notification { .. } => return false,
        };
        let Some(sender) = self.calls.remove(&id) else {
            return false;
        };
        let result = match incoming {
            McpIncoming::Result { result, .. } => Ok(result.clone()),
            McpIncoming::Error { .. } => {
                Err(ToolFailure::source(ToolSource::Device, FailureClass::Error))
            }
            McpIncoming::Notification { .. } => unreachable!("notifications have no request id"),
        };
        let _ = sender.send(result);
        true
    }

    #[cfg(test)]
    pub(crate) fn pending_count(&self) -> usize {
        self.pending_discovery.len() + self.calls.len()
    }

    pub(crate) fn reap_cancelled_calls(&mut self) {
        self.discard_closed_call_senders();
    }

    fn discard_closed_call_senders(&mut self) {
        self.calls.retain(|_, sender| !sender.is_closed());
    }
}
