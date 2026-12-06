//! Web / HTML tools: `fetch_html` and the `html_*` extractors.
//!
//! TODO: the HTML helpers in `parser`/`extract` overlap with `crates/web-crawl/markup`;
//! merging them is out of scope here (see redesign doc, TK section 6).

mod extract;
mod parser;
mod tool;
mod workspace;

pub(crate) use tool::{HTML_TOOL_NAMES, web_host_tools};
#[cfg(test)]
pub(crate) use tool::{HtmlTool, HtmlToolKind};
pub(crate) use workspace::HtmlWorkspace;

#[cfg(test)]
mod tests;
