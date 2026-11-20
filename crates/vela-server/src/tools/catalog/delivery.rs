use crate::{config::McpResultDelivery, tools::device_mcp::LlmVisibleTool};
use std::collections::HashMap;

use super::ToolRoute;

pub(super) fn round_result_delivery(
    routes: &[Option<&ToolRoute>],
    device_default: McpResultDelivery,
    device_tool_delivery: &HashMap<String, McpResultDelivery>,
) -> McpResultDelivery {
    routes
        .iter()
        .fold(McpResultDelivery::Silent, |selected, route| {
            let delivery = route
                .as_ref()
                .map(|route| route_delivery(route, device_default, device_tool_delivery))
                .unwrap_or(device_default);
            match (selected, delivery) {
                (McpResultDelivery::LlmThenTts, _) | (_, McpResultDelivery::LlmThenTts) => {
                    McpResultDelivery::LlmThenTts
                }
                (McpResultDelivery::DirectTts, _) | (_, McpResultDelivery::DirectTts) => {
                    McpResultDelivery::DirectTts
                }
                _ => McpResultDelivery::Silent,
            }
        })
}

fn route_delivery(
    route: &ToolRoute,
    device_default: McpResultDelivery,
    device_tool_delivery: &HashMap<String, McpResultDelivery>,
) -> McpResultDelivery {
    match route {
        ToolRoute::DeviceMcp(tool) => device_delivery(tool, device_default, device_tool_delivery),
        // System and External speak through the LLM without forcing a continuation (M7).
        ToolRoute::Host(_) | ToolRoute::External { .. } => McpResultDelivery::LlmThenTts,
        // Builtins and Disabled builtins share the continuation rule owned by `ToolRoute`.
        route if route.requires_llm_continuation() => McpResultDelivery::LlmThenTts,
        ToolRoute::Builtin(_) | ToolRoute::Disabled { .. } => device_default,
    }
}

fn device_delivery(
    tool: &LlmVisibleTool,
    device_default: McpResultDelivery,
    device_tool_delivery: &HashMap<String, McpResultDelivery>,
) -> McpResultDelivery {
    device_tool_delivery
        .get(&tool.original_name)
        .copied()
        .unwrap_or(device_default)
}
