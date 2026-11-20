//! Device MCP wire types, session link, and result normalization.

mod link;
mod outcome;
mod wire;

pub(crate) use link::{DeviceCallDelivery, DeviceMcpLink, PendingDiscoveryKind};
pub(crate) use outcome::{device_outcome, log_action_envelope_shape};
pub use wire::{
    DiscoveredTool, LlmVisibleTool, McpIncoming, McpOutgoing, McpRequestId, VisionCapability,
    parse_incoming, parse_tools_page, sanitize_tool_name, visible_tools,
};
