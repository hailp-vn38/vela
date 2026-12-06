//! `HostTool`s owned by the server (moved out of `orchestrator_flow_rs`).

mod host;
mod report;
mod web;

pub(crate) use report::report_host_tools;
pub(crate) use web::{HTML_TOOL_NAMES, HtmlWorkspace, web_host_tools};

/// Names of tools the server registers itself; the flow toolkit's copies are dropped.
pub(crate) fn is_server_owned(name: &str) -> bool {
    HTML_TOOL_NAMES.contains(&name) || matches!(name, "markdown_create" | "markdown_read")
}
#[cfg(test)]
pub(crate) use web::{HtmlTool, HtmlToolKind};
