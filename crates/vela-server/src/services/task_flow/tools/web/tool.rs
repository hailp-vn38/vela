use std::sync::Arc;

use orchestrator_agent_rs::{
    HostTool, ToolContext, ToolDescriptor, ToolEffect, ToolError, ToolOutcome,
};
use serde_json::{Value, json};

use super::extract::{extract_article, extract_feed_items, extract_links, extract_metadata};
use super::parser::{clean_noise_tags, collapse_ws, find_elements, strip_tags};
use super::workspace::HtmlWorkspace;
use crate::services::task_flow::tools::host::{host_tool_err, host_tool_outcome};

/// Giới hạn ký tự nội dung bài viết trả về cho model để không tràn context.
const MAX_ARTICLE_CHARS: usize = 24_000;

/// Danh sách toàn bộ 6 tên tool HTML để khai báo nhanh trong `AgentDefinition::with_allowed_tools(HTML_TOOL_NAMES)`.
pub const HTML_TOOL_NAMES: [&str; 6] = [
    "fetch_html",
    "html_extract_metadata",
    "html_extract_article",
    "html_extract_feed",
    "html_extract_links",
    "html_select_elements",
];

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
        let url_prop = json!({"type": "string", "description": "http(s) URL of the web page"});
        match self.kind {
            HtmlToolKind::FetchHtml => ToolDescriptor {
                name: "fetch_html".into(),
                description: "Fetch raw HTML from an http(s) URL, cache it in memory for subsequent HTML tools, and return a structural overview of the page (including article_tag_count to distinguish single articles from category/listing pages).".into(),
                input_schema: json!({
                    "type": "object",
                    "properties": {"url": url_prop},
                    "required": ["url"],
                    "additionalProperties": false
                }),
                effect: ToolEffect::ReadOnly,
            },
            HtmlToolKind::ExtractMetadata => ToolDescriptor {
                name: "html_extract_metadata".into(),
                description: "Extract metadata from the HTML page at URL: <title>, meta description, OpenGraph tags, canonical URL, published date, author, and JSON-LD NewsArticle fields.".into(),
                input_schema: json!({
                    "type": "object",
                    "properties": {"url": url_prop},
                    "required": ["url"],
                    "additionalProperties": false
                }),
                effect: ToolEffect::ReadOnly,
            },
            HtmlToolKind::ExtractArticle => ToolDescriptor {
                name: "html_extract_article".into(),
                description: "Extract the main readable article content (title, sapo/lead, headings, paragraphs, bullet points, and content images) from a single article HTML page.".into(),
                input_schema: json!({
                    "type": "object",
                    "properties": {"url": url_prop},
                    "required": ["url"],
                    "additionalProperties": false
                }),
                effect: ToolEffect::ReadOnly,
            },
            HtmlToolKind::ExtractFeed => ToolDescriptor {
                name: "html_extract_feed".into(),
                description: "Extract a list of news/article cards ({title, url, snippet}) from a category or listing page (e.g. https://vnexpress.net/thoi-su). Use the returned article URLs with fetch_html + html_extract_article to read each article's full detail.".into(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "url": url_prop,
                        "limit": {
                            "type": "integer",
                            "description": "Maximum number of news items to return (1..=30, default 10)"
                        }
                    },
                    "required": ["url"],
                    "additionalProperties": false
                }),
                effect: ToolEffect::ReadOnly,
            },
            HtmlToolKind::ExtractLinks => ToolDescriptor {
                name: "html_extract_links".into(),
                description: "Extract hyperlinks (<a href>) with anchor text from the article body or the entire HTML page. Useful for finding related articles on the same topic.".into(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "url": url_prop,
                        "scope": {
                            "type": "string",
                            "enum": ["article", "all"],
                            "description": "Where to extract links from: 'article' (main content region) or 'all' (whole page)"
                        },
                        "limit": {
                            "type": "integer",
                            "description": "Maximum number of links to return (1..=30)"
                        }
                    },
                    "required": ["url"],
                    "additionalProperties": false
                }),
                effect: ToolEffect::ReadOnly,
            },
            HtmlToolKind::SelectElements => ToolDescriptor {
                name: "html_select_elements".into(),
                description: "Select HTML elements by tag name (e.g. 'h1', 'h2', 'p', 'article', 'div') and optional attribute substring filter, returning their cleaned text content.".into(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "url": url_prop,
                        "tag": {
                            "type": "string",
                            "description": "HTML tag name to extract, e.g. h1, h2, p, article, div"
                        },
                        "attr_contains": {
                            "type": "string",
                            "description": "Optional substring that the opening tag attributes must contain (e.g. id or class name)"
                        },
                        "limit": {
                            "type": "integer",
                            "description": "Maximum number of matching elements to return (1..=30)"
                        }
                    },
                    "required": ["url", "tag"],
                    "additionalProperties": false
                }),
                effect: ToolEffect::ReadOnly,
            },
        }
    }

    async fn execute(&self, ctx: ToolContext, args: Value) -> Result<ToolOutcome, ToolError> {
        let url = str_arg(&args, "url")?.to_string();
        let (html, from_cache) = self.ws.get_or_fetch(&ctx, &url).await?;

        match self.kind {
            HtmlToolKind::FetchHtml => {
                let meta = extract_metadata(&html);
                let article_count = find_elements(&html, "article").len();
                let overview = json!({
                    "url": url,
                    "cached": from_cache,
                    "bytes": html.len(),
                    "title": meta["title"],
                    "description": meta["description"],
                    "article_tag_count": article_count,
                    "has_main_tag": !find_elements(&html, "main").is_empty(),
                    "h1_count": find_elements(&html, "h1").len(),
                    "h2_count": find_elements(&html, "h2").len(),
                    "h3_count": find_elements(&html, "h3").len(),
                    "p_count": find_elements(&html, "p").len(),
                });
                let meta_out = json!({"url": url, "bytes": html.len()});
                Ok(host_tool_outcome(
                    &ctx,
                    serde_json::to_string_pretty(&overview).unwrap_or_default(),
                    meta_out,
                ))
            }
            HtmlToolKind::ExtractMetadata => {
                ctx.progress("Đang trích xuất metadata từ HTML...");
                let meta = extract_metadata(&html);
                Ok(host_tool_outcome(
                    &ctx,
                    serde_json::to_string_pretty(&meta).unwrap_or_default(),
                    json!({"url": url}),
                ))
            }
            HtmlToolKind::ExtractArticle => {
                ctx.progress("Đang bóc tách nội dung bài viết từ HTML...");
                let article = extract_article(&html);
                let mut body = String::new();
                if !article.title.is_empty() {
                    body.push_str(&format!("# {}\n\n", article.title));
                }
                if !article.sapo.is_empty() {
                    body.push_str(&format!("**Tóm lược (Sapo):** {}\n\n", article.sapo));
                }
                if !article.sections.is_empty() {
                    body.push_str("## Nội dung trong trang\n\n");
                    for s in &article.sections {
                        body.push_str(s);
                        body.push_str("\n\n");
                    }
                }
                if !article.images.is_empty() {
                    body.push_str("## Ảnh / Infographic trong bài\n\n");
                    for img in &article.images {
                        let alt = img["alt"].as_str().unwrap_or("").trim();
                        let src = img["url"].as_str().unwrap_or("").trim();
                        let label = if alt.is_empty() { "image" } else { alt };
                        body.push_str(&format!("- ![{label}]({src})\n"));
                    }
                }
                let total_chars = body.chars().count();
                let truncated: String = body.chars().take(MAX_ARTICLE_CHARS).collect();
                Ok(host_tool_outcome(
                    &ctx,
                    truncated,
                    json!({
                        "url": url,
                        "title": article.title,
                        "paragraph_count": article.sections.len(),
                        "image_count": article.images.len(),
                        "chars": total_chars
                    }),
                ))
            }
            HtmlToolKind::ExtractFeed => {
                ctx.progress("Đang trích xuất danh sách bài viết từ trang chuyên mục...");
                let limit = args
                    .get("limit")
                    .and_then(Value::as_u64)
                    .unwrap_or(10)
                    .clamp(1, 30) as usize;
                let items = extract_feed_items(&html, &url, limit);
                Ok(host_tool_outcome(
                    &ctx,
                    serde_json::to_string_pretty(&json!({
                        "url": url,
                        "count": items.len(),
                        "items": items
                    }))
                    .unwrap_or_default(),
                    json!({"url": url, "count": items.len()}),
                ))
            }
            HtmlToolKind::ExtractLinks => {
                let scope = args
                    .get("scope")
                    .and_then(Value::as_str)
                    .unwrap_or("article");
                let limit = args
                    .get("limit")
                    .and_then(Value::as_u64)
                    .unwrap_or(15)
                    .clamp(1, 30) as usize;
                let article_only = scope != "all";
                let links = extract_links(&html, &url, article_only, limit);
                Ok(host_tool_outcome(
                    &ctx,
                    serde_json::to_string_pretty(&json!({
                        "url": url,
                        "scope": if article_only { "article" } else { "all" },
                        "count": links.len(),
                        "links": links
                    }))
                    .unwrap_or_default(),
                    json!({"url": url, "count": links.len()}),
                ))
            }
            HtmlToolKind::SelectElements => {
                let tag = str_arg(&args, "tag")?.to_ascii_lowercase();
                let filter = args
                    .get("attr_contains")
                    .and_then(Value::as_str)
                    .map(|s| s.to_ascii_lowercase());
                let limit = args
                    .get("limit")
                    .and_then(Value::as_u64)
                    .unwrap_or(15)
                    .clamp(1, 30) as usize;
                let cleaned = clean_noise_tags(&html);
                let mut items = Vec::new();
                for (attrs, inner) in find_elements(&cleaned, &tag) {
                    if let Some(ref needle) = filter {
                        if !attrs.to_ascii_lowercase().contains(needle) {
                            continue;
                        }
                    }
                    let text = strip_tags(&inner);
                    if !text.is_empty() {
                        items.push(json!({
                            "attrs": collapse_ws(&attrs),
                            "text": text
                        }));
                        if items.len() >= limit {
                            break;
                        }
                    }
                }
                Ok(host_tool_outcome(
                    &ctx,
                    serde_json::to_string_pretty(&json!({
                        "url": url,
                        "tag": tag,
                        "count": items.len(),
                        "elements": items
                    }))
                    .unwrap_or_default(),
                    json!({"url": url, "tag": tag, "count": items.len()}),
                ))
            }
        }
    }
}
