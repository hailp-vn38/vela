//! `HostTool`s owned by the server (host tools of the `orchestrator` crate).

mod host;
pub(crate) mod media;
mod pdf;
mod report;
pub(crate) mod sources;
mod web;
pub(crate) mod wiki;
mod youtube;

pub(crate) use host::{host_tool_err, host_tool_outcome};
pub(crate) use report::report_host_tools;
pub(crate) use web::{HtmlWorkspace, web_host_tools};

#[cfg(test)]
pub(crate) use web::{HtmlTool, HtmlToolKind};

#[cfg(test)]
mod test_support;
#[cfg(test)]
mod tests;
