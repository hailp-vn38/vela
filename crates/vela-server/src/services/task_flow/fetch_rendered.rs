use std::{sync::Arc, time::Duration};

use crate::browser::{self, Browser};
use orchestrator_agent_rs::{
    ArtifactInput, HostTool, ToolContext, ToolDescriptor, ToolEffect, ToolError, ToolOutcome,
};
use orchestrator_flow_rs::HtmlWorkspace;
use serde_json::{Value, json};

const FETCH_TIMEOUT: Duration = Duration::from_secs(30);
const TOOL_TIMEOUT: Duration = Duration::from_secs(40);
const MAX_HTML_BYTES: usize = 2 * 1024 * 1024;

pub(crate) struct FetchRenderedHtmlTool {
    browser: Arc<dyn Browser>,
    html_workspace: Arc<HtmlWorkspace>,
}

impl FetchRenderedHtmlTool {
    pub(crate) fn new(browser: Arc<dyn Browser>, html_workspace: Arc<HtmlWorkspace>) -> Self {
        Self {
            browser,
            html_workspace,
        }
    }
}

#[async_trait::async_trait]
impl HostTool for FetchRenderedHtmlTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "fetch_rendered_html".into(),
            description: "Render one http(s) page in the isolated Crawl browser and cache its HTML for html_extract_* tools. Use only when fetch_html shows the page is empty or has too little content because it needs JavaScript; this tool has no raw-fetch fallback and requires the Crawl browser role to be available.".into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "url": {"type": "string", "description": "http(s) URL of the page that needs JavaScript rendering"}
                },
                "required": ["url"],
                "additionalProperties": false
            }),
            effect: ToolEffect::ReadOnly,
        }
    }

    fn timeout(&self) -> Option<Duration> {
        Some(TOOL_TIMEOUT)
    }

    async fn execute(&self, ctx: ToolContext, args: Value) -> Result<ToolOutcome, ToolError> {
        let url = args
            .get("url")
            .and_then(Value::as_str)
            .filter(|url| !url.trim().is_empty())
            .ok_or_else(|| tool_error("INVALID_ARGUMENT", "url must be a non-empty string"))?;

        ctx.progress("Đang render trang bằng browser...");
        let page = browser::crawl::fetch_rendered(
            self.browser.as_ref(),
            url,
            browser::crawl::CrawlLimits {
                timeout: FETCH_TIMEOUT,
                max_html_bytes: MAX_HTML_BYTES,
            },
        )
        .await
        .map_err(crawl_tool_error)?;

        let html = page.html;
        let size_bytes = html.len();
        let artifact = ctx
            .artifacts()
            .put(ArtifactInput::primary_bytes(
                "rendered-page.html",
                "text/html; charset=utf-8",
                html.as_bytes().to_vec(),
            ))
            .await
            .map_err(|_| {
                tool_error(
                    "TOOL_RETRY_LATER",
                    "rendered HTML artifact could not be saved",
                )
            })?;

        self.html_workspace.insert_cached_html(url.to_owned(), html);
        let final_url = page.final_url;
        let artifact_id = artifact.id;
        let content = json!({
            "url": url,
            "final_url": final_url.clone(),
            "http_status": page.http_status,
            "bytes": size_bytes,
            "artifact_id": artifact_id.clone(),
        });

        Ok(ToolOutcome {
            call_id: ctx.scope().tool_call_id.clone(),
            content: serde_json::to_string_pretty(&content).unwrap_or_default(),
            metadata: json!({
                "url": url,
                "final_url": final_url,
                "http_status": page.http_status,
                "bytes": size_bytes,
                "artifact_id": artifact_id,
            }),
        })
    }
}

fn crawl_tool_error(error: browser::crawl::CrawlError) -> ToolError {
    use browser::crawl::CrawlError;

    match error {
        CrawlError::Unavailable(reason) => tool_error(
            "BROWSER_UNAVAILABLE",
            &format!("Crawl browser role is unavailable: {reason}"),
        ),
        CrawlError::Browser(browser::BrowserError::Unavailable(reason)) => tool_error(
            "BROWSER_UNAVAILABLE",
            &format!("Crawl browser role is unavailable: {reason}"),
        ),
        CrawlError::InvalidUrl => tool_error(
            "INVALID_URL",
            "URL must be an absolute http(s) URL without userinfo",
        ),
        CrawlError::BlockedAddress => tool_error(
            "URL_BLOCKED",
            "URL resolves to a private or local network address",
        ),
        CrawlError::Dns => tool_error("DNS_FAILED", "URL host could not be resolved"),
        CrawlError::HtmlTooLarge { limit } => tool_error(
            "HTML_TOO_LARGE",
            &format!("rendered HTML exceeds the {limit}-byte limit"),
        ),
        other => tool_error("RENDERED_FETCH_FAILED", &other.to_string()),
    }
}

fn tool_error(code: &str, message: &str) -> ToolError {
    ToolError {
        code: code.into(),
        message: message.into(),
    }
}

#[cfg(test)]
mod tests;
