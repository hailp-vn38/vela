use crate::tools::{Access, CallCtx, Policy, ToolError, ToolResult, WikiTools};
use crate::{Wiki, WikiConfig};
use serde_json::Value;
use tempfile::TempDir;

mod access;
mod budget;
mod calls;
mod catalog;
mod contract;
mod reads;
mod writes;

pub(super) fn open(dir: &TempDir) -> Wiki {
    Wiki::builder(WikiConfig::new(dir.path())).open().unwrap()
}

pub(super) fn fixture() -> (TempDir, Wiki) {
    let dir = TempDir::new().unwrap();
    let wiki = open(&dir);
    (dir, wiki)
}

pub(super) async fn call(
    tools: &WikiTools,
    access: Access,
    name: &str,
    args: Value,
) -> Result<ToolResult, ToolError> {
    tools.call(&CallCtx::new(access), name, args).await
}

pub(super) fn mcp(wiki: &Wiki) -> WikiTools {
    wiki.tools().with_policy(Policy::mcp_default())
}
