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
        ToolRoute::Builtin(tool) => match tool {
            crate::tools::builtin::BuiltinTool::TaskSuite
            | crate::tools::builtin::BuiltinTool::Reminder
            | crate::tools::builtin::BuiltinTool::Memory
            | crate::tools::builtin::BuiltinTool::Wiki => McpResultDelivery::LlmThenTts,
            crate::tools::builtin::BuiltinTool::EndConversation
            | crate::tools::builtin::BuiltinTool::SwitchTemplate => device_default,
        },
        ToolRoute::DeviceMcp(tool) => device_delivery(tool, device_default, device_tool_delivery),
        ToolRoute::SystemMcp(_) | ToolRoute::ExternalMcp(_, _) => McpResultDelivery::LlmThenTts,
        ToolRoute::Disabled { code } => match *code {
            "memory_disabled" | "wiki_disabled" | "reminders_disabled" => {
                McpResultDelivery::LlmThenTts
            }
            _ => device_default,
        },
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
