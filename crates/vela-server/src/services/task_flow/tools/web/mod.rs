//! Web / HTML tools: `fetch_html` and the `html_*` extractors.
//!
//! TODO: the HTML helpers in `parser`/`extract` overlap with `crates/web-crawl/markup`;
//! merging them is out of scope here (see redesign doc, TK section 6).

mod extract;
mod metadata;
mod parser;
pub(crate) use parser::get_attr;
mod text;
mod tool;
mod workspace;

pub(crate) use tool::web_host_tools;
#[cfg(test)]
pub(crate) use tool::{HtmlTool, HtmlToolKind};
pub(crate) use workspace::HtmlWorkspace;

#[cfg(test)]
mod tests;
