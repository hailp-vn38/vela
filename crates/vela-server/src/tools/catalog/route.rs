use crate::{
    providers::llm::ToolDefinition,
    tools::{
        builtin::BuiltinTool,
        device_mcp::LlmVisibleTool,
        host::HostRoute,
    },
};

/// A capability admitted to this Voice Session's immutable catalog.
#[derive(Clone)]
pub(crate) enum ToolRoute {
    Builtin(BuiltinTool),
    Host(HostRoute),
    DeviceMcp(LlmVisibleTool),
    External { server: usize, tool: usize },
    Disabled { code: &'static str },
}

impl ToolRoute {
    pub(crate) fn requires_llm_continuation(&self) -> bool {
        match self {
            Self::Builtin(
                BuiltinTool::TaskSuite
                | BuiltinTool::Reminder
                | BuiltinTool::Memory
                | BuiltinTool::Wiki,
            ) => true,
            Self::Host(route) => route.requires_llm_continuation,
            Self::Disabled { code } => matches!(
                *code,
                "memory_disabled" | "wiki_disabled" | "reminders_disabled"
            ),
            _ => false,
        }
    }
}

#[derive(Clone)]
pub(crate) struct CatalogCandidate {
    pub(crate) name: String,
    pub(crate) definition: Option<ToolDefinition>,
    pub(crate) route: ToolRoute,
    pub(crate) source: super::builder::CatalogSource,
    pub(crate) builtin: bool,
}
