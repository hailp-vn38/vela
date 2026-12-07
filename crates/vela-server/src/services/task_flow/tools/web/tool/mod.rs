use std::sync::Arc;

use orchestrator::{HostTool, ToolContext, ToolDescriptor, ToolError, ToolOutcome};
use serde_json::Value;

use super::workspace::HtmlWorkspace;
use crate::services::task_flow::tools::host::host_tool_err;

mod descriptor;
mod run;

fn str_arg<'a>(args: &'a Value, key: &str) -> Result<&'a str, ToolError> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| host_tool_err("INVALID_ARGUMENT", format!("Thiếu hoặc rỗng: {key}")))
}

/// Phân loại 6 công cụ xử lý HTML trong `HtmlTool`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HtmlToolKind {
    FetchHtml,
    ExtractMetadata,
    ExtractArticle,
    ExtractFeed,
    ExtractLinks,
    SelectElements,
}

impl HtmlToolKind {
    pub const ALL: [Self; 6] = [
        Self::FetchHtml,
        Self::ExtractMetadata,
        Self::ExtractArticle,
        Self::ExtractFeed,
        Self::ExtractLinks,
        Self::SelectElements,
    ];
}

/// `HostTool` thực thi một trong 6 thao tác tải/bóc tách HTML trên `HtmlWorkspace`.
pub struct HtmlTool {
    ws: Arc<HtmlWorkspace>,
    kind: HtmlToolKind,
}

impl HtmlTool {
    pub fn new(ws: Arc<HtmlWorkspace>, kind: HtmlToolKind) -> Arc<Self> {
        Arc::new(Self { ws, kind })
    }
}

/// Xuất trọn bộ 6 `HostTool` xử lý Web/HTML (`fetch_html`, `html_extract_metadata`,
/// `html_extract_article`, `html_extract_feed`, `html_extract_links`, `html_select_elements`).
pub fn web_host_tools(ws: Arc<HtmlWorkspace>) -> Vec<Arc<dyn HostTool>> {
    HtmlToolKind::ALL
        .into_iter()
        .map(|kind| HtmlTool::new(Arc::clone(&ws), kind) as Arc<dyn HostTool>)
        .collect()
}

#[async_trait::async_trait]
impl HostTool for HtmlTool {
    fn descriptor(&self) -> ToolDescriptor {
        descriptor::descriptor(self.kind)
    }

    async fn execute(&self, ctx: ToolContext, args: Value) -> Result<ToolOutcome, ToolError> {
        let url = str_arg(&args, "url")?.to_string();
        let (html, from_cache) = self.ws.get_or_fetch(&ctx, &url).await?;
        let run = match self.kind {
            HtmlToolKind::FetchHtml => run::fetch_overview,
            HtmlToolKind::ExtractMetadata => run::metadata,
            HtmlToolKind::ExtractArticle => run::article,
            HtmlToolKind::ExtractFeed => run::feed,
            HtmlToolKind::ExtractLinks => run::links,
            HtmlToolKind::SelectElements => run::select_elements,
        };
        run(&ctx, &args, &url, &html, from_cache)
    }
}
