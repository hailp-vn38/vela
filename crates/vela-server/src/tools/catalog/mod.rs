//! Immutable per-session catalog: definitions and the route for every admitted tool name.

mod builder;
mod delivery;
mod route;

pub(crate) use builder::{CatalogBuilder, CatalogSource};
pub(super) use route::CatalogCandidate;
pub(crate) use route::ToolRoute;

use crate::{config::McpResultDelivery, providers::llm::ToolDefinition};
use std::collections::HashMap;

#[cfg(test)]
mod tests;

#[derive(Clone, Default)]
pub(crate) struct SessionToolCatalog {
    definitions: Vec<ToolDefinition>,
    routes: HashMap<String, ToolRoute>,
    offers_other_answer_changing_tools: bool,
    has_task_suite_tools: bool,
    builder: CatalogBuilder,
}

impl SessionToolCatalog {
    pub(crate) fn definitions(&self) -> &[ToolDefinition] {
        &self.definitions
    }

    pub(crate) fn resolve(&self, llm_name: &str) -> Option<&ToolRoute> {
        self.routes.get(llm_name)
    }

    pub(crate) fn delivery(
        &self,
        routes: &[Option<&ToolRoute>],
        device_default: McpResultDelivery,
        device_tool_delivery: &HashMap<String, McpResultDelivery>,
    ) -> McpResultDelivery {
        delivery::round_result_delivery(routes, device_default, device_tool_delivery)
    }

    pub(crate) fn requires_llm_continuation(&self, route: &ToolRoute) -> bool {
        route.requires_llm_continuation()
    }

    pub(crate) fn offers_answer_changing_tools(&self, llm_supports_tools: bool) -> bool {
        self.offers_other_answer_changing_tools || (self.has_task_suite_tools && llm_supports_tools)
    }

    /// Device discovery is the only post-admission catalog update. Rebuilding from the retained
    /// source snapshot ensures collisions with External or System tools remove both candidates.
    pub(crate) fn with_device_tools(
        &self,
        tools: Vec<crate::tools::device_mcp::LlmVisibleTool>,
    ) -> Self {
        let mut builder = self.builder.clone();
        builder.remove_source(CatalogSource::Device);
        builder.add_device_tools(tools);
        builder.build()
    }
}

impl CatalogBuilder {
    pub(crate) fn build(self) -> SessionToolCatalog {
        self.build_catalog()
    }
}
