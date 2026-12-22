//! Session-owned request correlation for Device MCP.

use std::{
    collections::{HashMap, VecDeque},
    time::Instant,
};

use serde_json::Value;
use tokio::sync::oneshot;

use crate::tools::outcome::{FailureClass, ToolFailure, ToolSource};

use super::wire::{
    DiscoveredTool, LlmVisibleTool, McpIncoming, McpOutgoing, McpRequestId, VisionCapability,
};

pub(crate) type DeviceReply = Result<Value, ToolFailure>;

const MAX_LATE_CALL_TOMBSTONES: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DeviceCallDelivery {
    NotCall,
    Delivered,
    LateDiscarded,
}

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
#[derive(Default)]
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
    late_calls: VecDeque<McpRequestId>,
    pub(crate) vision: Option<VisionCapability>,
}

impl DeviceMcpLink {
    /// The link one session starts with: enabled only when both the client and the deployment
    /// take part in Device MCP.
    pub(crate) fn admitted(
        client_advertised: bool,
        config: &crate::config::McpConfig,
        vision: Option<VisionCapability>,
    ) -> Self {
        Self {
            enabled: client_advertised && config.enabled,
            result_delivery: config.result_delivery,
            tool_delivery: config
                .tool_policy
                .iter()
                .map(|policy| (policy.name.clone(), policy.result_delivery))
                .collect(),
            call_timeout: std::time::Duration::from_millis(config.call_timeout_ms),
            discovery_timeout: std::time::Duration::from_millis(config.discovery_timeout_ms),
            vision,
            ..Self::default()
        }
    }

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
        self.reap_cancelled_calls();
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

    /// Deliver a correlated tool response, identifying a cancellation even after its sender was
    /// removed by the periodic reaper. Tombstones are bounded and never contain tool data.
    pub(crate) fn on_incoming_call(&mut self, incoming: &McpIncoming) -> DeviceCallDelivery {
        let id = match incoming {
            McpIncoming::Result { id, .. } | McpIncoming::Error { id, .. } => *id,
            McpIncoming::Notification { .. } => return DeviceCallDelivery::NotCall,
        };
        let Some(sender) = self.calls.remove(&id) else {
            return if self.late_calls.contains(&id) {
                DeviceCallDelivery::LateDiscarded
            } else {
                DeviceCallDelivery::NotCall
            };
        };
        let result = match incoming {
            McpIncoming::Result { result, .. } => Ok(result.clone()),
            McpIncoming::Error { .. } => {
                Err(ToolFailure::source(ToolSource::Device, FailureClass::Error))
            }
            McpIncoming::Notification { .. } => unreachable!("notifications have no request id"),
        };
        if sender.send(result).is_ok() {
            DeviceCallDelivery::Delivered
        } else {
            self.remember_late_call(id);
            DeviceCallDelivery::LateDiscarded
        }
    }

    #[cfg(test)]
    pub(crate) fn pending_count(&self) -> usize {
        self.pending_discovery.len() + self.calls.len()
    }

    pub(crate) fn reap_cancelled_calls(&mut self) {
        let closed = self
            .calls
            .iter()
            .filter_map(|(id, sender)| sender.is_closed().then_some(*id))
            .collect::<Vec<_>>();
        for id in closed {
            self.calls.remove(&id);
            self.remember_late_call(id);
        }
    }

    fn remember_late_call(&mut self, id: McpRequestId) {
        if self.late_calls.contains(&id) {
            return;
        }
        self.late_calls.push_back(id);
        if self.late_calls.len() > MAX_LATE_CALL_TOMBSTONES {
            self.late_calls.pop_front();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{DeviceCallDelivery, DeviceMcpLink, DeviceReply, MAX_LATE_CALL_TOMBSTONES};
    use crate::tools::device_mcp::McpIncoming;
    use serde_json::json;

    fn begin_call(
        link: &mut DeviceMcpLink,
    ) -> (
        super::super::McpRequestId,
        tokio::sync::oneshot::Receiver<DeviceReply>,
    ) {
        link.ready = true;
        let (id, _, response) = link
            .begin_call("lamp_on".into(), json!({}))
            .expect("a ready Device MCP link admits a call");
        (id, response)
    }

    #[tokio::test]
    async fn live_device_response_is_delivered_to_its_receiver() {
        let mut link = DeviceMcpLink::default();
        let (id, response) = begin_call(&mut link);
        let result = json!({"content":[{"type":"text","text":"ok"}]});

        assert_eq!(
            link.on_incoming_call(&McpIncoming::Result {
                id,
                result: result.clone(),
            }),
            DeviceCallDelivery::Delivered
        );
        assert_eq!(response.await.expect("sender delivers"), Ok(result));
    }

    #[test]
    fn device_response_after_receiver_drop_is_late_before_reap() {
        let mut link = DeviceMcpLink::default();
        let (id, response) = begin_call(&mut link);
        drop(response);

        assert_eq!(
            link.on_incoming_call(&McpIncoming::Result {
                id,
                result: json!({})
            }),
            DeviceCallDelivery::LateDiscarded
        );
    }

    #[test]
    fn device_response_after_receiver_drop_is_late_after_reap() {
        let mut link = DeviceMcpLink::default();
        let (id, response) = begin_call(&mut link);
        drop(response);
        link.reap_cancelled_calls();

        assert_eq!(
            link.on_incoming_call(&McpIncoming::Result {
                id,
                result: json!({})
            }),
            DeviceCallDelivery::LateDiscarded
        );
    }

    #[test]
    fn late_call_tombstones_are_bounded() {
        let mut link = DeviceMcpLink::default();
        let mut oldest_id = None;
        for index in 0..=MAX_LATE_CALL_TOMBSTONES {
            let (id, response) = begin_call(&mut link);
            drop(response);
            link.reap_cancelled_calls();
            if index == 0 {
                oldest_id = Some(id);
            }
        }

        assert_eq!(link.late_calls.len(), MAX_LATE_CALL_TOMBSTONES);
        assert_eq!(
            link.on_incoming_call(&McpIncoming::Result {
                id: oldest_id.expect("the first call has an id"),
                result: json!({}),
            }),
            DeviceCallDelivery::NotCall
        );
    }
}
