//! `markdown_create` / `markdown_read` report tools.

mod create;
mod read;

use std::path::PathBuf;
use std::sync::Arc;

use orchestrator_agent_rs::HostTool;

use create::MarkdownCreateTool;
use read::MarkdownReadTool;

/// Xuất cặp `HostTool` `[markdown_create, markdown_read]` gắn với `reports_dir`.
pub fn report_host_tools(reports_dir: impl Into<PathBuf>) -> Vec<Arc<dyn HostTool>> {
    let dir = reports_dir.into();
    vec![
        Arc::new(MarkdownCreateTool::new(dir.clone())),
        Arc::new(MarkdownReadTool::new(dir)),
    ]
}

#[cfg(test)]
mod tests;
