//! Immutable admission catalog: LLM-visible definitions, routing and result-delivery selection.

use super::*;

use crate::{
    config::McpResultDelivery,
    providers::llm::ToolDefinition,
    tools::{
        builtin::{
            BuiltinTool, exit_tool_definition, is_legacy_reminder_tool_name,
            memory_tool_definitions, reminder_tool_definitions, switch_template_tool_definition,
            wiki_tool_definitions,
        },
        device_mcp::LlmVisibleTool,
        external_mcp::{ResolvedExternalMcp, ResolvedExternalTool},
    },
};

/// A builtin tool must not be shadowed by, or shadow, a Device MCP tool. Sanitized MCP names can
/// never contain a dot, so the dotted server action is unambiguous while the exit tool is filtered.
pub(super) fn is_builtin_tool_name(name: &str) -> bool {
    BuiltinTool::from_name(name).is_some()
}

/// Where one ToolCall goes, decided from the name the model used and nothing else.
///
/// Every arm is a capability this session was actually admitted with, so resolving to one is a
/// statement about this session's immutable catalog rather than about what exists anywhere.
#[derive(Clone)]
pub(in super::super) enum ToolTarget {
    Builtin(BuiltinTool),
    SystemMcp(crate::tools::system_mcp::SessionSystemMcp),
    DeviceMcp(LlmVisibleTool),
    ExternalMcp(ResolvedExternalMcp, ResolvedExternalTool),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BuiltinResultPolicy {
    LlmThenTts,
    DeviceDefault,
}

fn builtin_result_policy(tool: BuiltinTool) -> BuiltinResultPolicy {
    match tool {
        BuiltinTool::TaskSuite
        | BuiltinTool::Reminder
        | BuiltinTool::Memory
        | BuiltinTool::Wiki => BuiltinResultPolicy::LlmThenTts,
        BuiltinTool::EndConversation | BuiltinTool::SwitchTemplate => {
            BuiltinResultPolicy::DeviceDefault
        }
    }
}

impl ToolTarget {
    /// Selects the result delivery for this admitted target.
    pub(in super::super) fn delivery(
        &self,
        device: &super::super::DeviceMcpState,
    ) -> McpResultDelivery {
        match self {
            Self::Builtin(tool) => match builtin_result_policy(*tool) {
                BuiltinResultPolicy::LlmThenTts => McpResultDelivery::LlmThenTts,
                BuiltinResultPolicy::DeviceDefault => device.result_delivery,
            },
            Self::DeviceMcp(tool) => device
                .tool_delivery
                .get(&tool.original_name)
                .copied()
                .unwrap_or(device.result_delivery),
            Self::SystemMcp(_) | Self::ExternalMcp(_, _) => McpResultDelivery::LlmThenTts,
        }
    }

    /// Whether this family must return to the LLM even when another call requested direct speech.
    pub(in super::super) fn requires_llm_continuation(&self) -> bool {
        matches!(self, Self::Builtin(tool) if builtin_result_policy(*tool) == BuiltinResultPolicy::LlmThenTts)
    }
}

impl SessionActor {
    /// Everything this session may call, in the order the model will see it.
    ///
    /// The order is the admission order, not a ranking: the catalog is immutable, so what this
    /// returns is a property of the session rather than a snapshot of anything that can change.
    pub(in super::super) fn available_llm_tools(&self) -> Vec<ToolDefinition> {
        let mut tools = vec![exit_tool_definition()];
        if let Some(ref handle) = self.job_submit {
            let defs = handle.tool_definitions();
            tools.extend(
                defs.into_iter()
                    .filter(|tool| !is_legacy_reminder_tool_name(&tool.name)),
            );
        }
        if self.reminder_tools.is_some() {
            tools.extend(reminder_tool_definitions());
        }
        if let Some(memory) = &self.session_memory {
            tools.extend(memory_tool_definitions(memory.mode));
        }
        if self.session_wiki.is_some() {
            tools.extend(wiki_tool_definitions());
        }
        if !self.switch_catalog.is_empty() {
            tools.push(switch_template_tool_definition(
                &self.switch_catalog.template_keys(),
            ));
        }
        let device_tools = self.mcp.visible.iter().map(|tool| ToolDefinition {
            name: tool.llm_name.clone(),
            description: tool.description.clone(),
            parameters: tool.input_schema.clone(),
        });
        let external_tools = self.external_mcp.servers().iter().flat_map(|server| {
            server.tools.iter().map(|tool| ToolDefinition {
                name: tool.llm_name.clone(),
                description: tool.description.clone(),
                parameters: tool.input_schema.clone(),
            })
        });
        let system_tools = self
            .system_mcp
            .iter()
            .flat_map(|system| system.tools.iter().cloned());
        tools.extend(
            device_tools
                .chain(external_tools)
                .chain(system_tools)
                .filter(|tool| !is_builtin_tool_name(&tool.name)),
        );
        tools
    }

    /// Whether this session holds a tool that can change the final answer.
    pub(in super::super) fn offers_answer_changing_tools(&self) -> bool {
        (self.job_submit.is_some() && self.llm_runtime.supports_tools())
            || self.reminder_tools.is_some()
            || self.session_memory.is_some()
            || self.session_wiki.is_some()
            || !self.mcp.visible.is_empty()
            || !self.external_mcp.is_empty()
            || self
                .system_mcp
                .as_ref()
                .is_some_and(|system| !system.tools.is_empty())
    }

    pub(in super::super) fn resolve_tool(&self, name: &str) -> Option<ToolTarget> {
        if let Some(builtin) = BuiltinTool::from_name(name) {
            if builtin == BuiltinTool::TaskSuite {
                return self
                    .job_submit
                    .as_ref()
                    .map(|_| ToolTarget::Builtin(builtin));
            }
            // Memory still resolves while disabled, allowing the adapter to return `memory_disabled`.
            return Some(ToolTarget::Builtin(builtin));
        }
        if let Some(tool) = self
            .mcp
            .visible
            .iter()
            .find(|tool| tool.llm_name == name)
            .cloned()
        {
            return Some(ToolTarget::DeviceMcp(tool));
        }
        if let Some(system) = &self.system_mcp
            && system.tools.iter().any(|tool| tool.name == name)
        {
            return Some(ToolTarget::SystemMcp(system.clone()));
        }
        self.external_mcp
            .find(name)
            .map(|(server, tool)| ToolTarget::ExternalMcp(server.clone(), tool.clone()))
    }

    /// Resolves how this round's results are delivered once all calls terminalize.
    pub(in super::super) fn round_result_delivery(
        &self,
        targets: &[Option<ToolTarget>],
    ) -> McpResultDelivery {
        targets
            .iter()
            .fold(McpResultDelivery::Silent, |selected, target| {
                let delivery = target
                    .as_ref()
                    .map(|target| target.delivery(&self.mcp))
                    .unwrap_or(self.mcp.result_delivery);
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
}
