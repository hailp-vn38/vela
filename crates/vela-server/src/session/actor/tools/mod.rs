pub(super) mod async_call;
mod builtin_actions;
mod catalog;
mod external;
pub(super) mod job;
mod memory;
mod round;
mod wiki;

use super::*;
pub(super) use crate::tools::catalog::ToolRoute;
use async_call::{AsyncCallSpec, ToolSource};

pub(super) fn is_builtin_tool_name(name: &str) -> bool {
    crate::tools::builtin::BuiltinTool::from_name(name).is_some()
}

impl SessionActor {
    pub(in super::super) fn available_llm_tools(
        &self,
    ) -> Vec<crate::providers::llm::ToolDefinition> {
        self.tool_catalog.definitions().to_vec()
    }

    pub(in super::super) fn offers_answer_changing_tools(&self) -> bool {
        self.tool_catalog
            .offers_answer_changing_tools(self.llm_runtime.supports_tools())
    }

    pub(in super::super) fn resolve_tool(&self, name: &str) -> Option<ToolRoute> {
        self.tool_catalog.resolve(name).cloned()
    }

    pub(in super::super) fn round_result_delivery(
        &self,
        routes: &[Option<ToolRoute>],
    ) -> crate::config::McpResultDelivery {
        let borrowed = routes.iter().map(Option::as_ref).collect::<Vec<_>>();
        self.tool_catalog
            .delivery(&borrowed, self.mcp.result_delivery, &self.mcp.tool_delivery)
    }
}

#[cfg(test)]
use crate::providers::llm::ToolCall;
#[cfg(test)]
use crate::tools::builtin::SWITCH_TEMPLATE_TOOL_NAME;
#[cfg(test)]
use tokio::sync::{mpsc, watch};

#[cfg(test)]
mod catalog_characterization_tests;
#[cfg(test)]
mod tests;

mod system;

#[cfg(test)]
mod async_call_tests;
#[cfg(test)]
mod job_tests;
#[cfg(test)]
#[path = "memory_tests.rs"]
mod memory_tests;
#[cfg(test)]
mod system_tests;
#[cfg(test)]
#[path = "wiki_tests.rs"]
mod wiki_tests;

#[cfg(test)]
mod device_mcp_characterization_tests;
