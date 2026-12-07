//! Execution of the six HTML tools on fetched HTML.

use orchestrator::{ToolContext, ToolError, ToolOutcome};
use serde_json::{Value, json};

use super::super::extract::{extract_article, extract_feed_items, extract_links};
use super::super::metadata::extract_metadata;
use super::super::parser::{clean_noise_tags, find_elements};
use super::super::text::{collapse_ws, strip_tags};
use super::str_arg;
use crate::services::task_flow::tools::host::host_tool_outcome;

/// Giới hạn ký tự nội dung bài viết trả về cho model để không tràn context.
const MAX_ARTICLE_CHARS: usize = 24_000;

pub(super) fn fetch_overview(
    ctx: &ToolContext,
    _args: &Value,
    url: &str,
    html: &str,
    from_cache: bool,
) -> Result<ToolOutcome, ToolError> {
    let meta = extract_metadata(html);
    let article_count = find_elements(html, "article").len();
    let overview = json!({
        "url": url,
        "cached": from_cache,
        "bytes": html.len(),
        "title": meta["title"],
        "description": meta["description"],
        "article_tag_count": article_count,
        "has_main_tag": !find_elements(html, "main").is_empty(),
        "h1_count": find_elements(html, "h1").len(),
        "h2_count": find_elements(html, "h2").len(),
        "h3_count": find_elements(html, "h3").len(),
        "p_count": find_elements(html, "p").len(),
    });
    let meta_out = json!({"url": url, "bytes": html.len()});
    Ok(host_tool_outcome(
        ctx,
        serde_json::to_string_pretty(&overview).unwrap_or_default(),
        meta_out,
    ))
}

pub(super) fn metadata(
    ctx: &ToolContext,
    _args: &Value,
    url: &str,
    html: &str,
    _from_cache: bool,
) -> Result<ToolOutcome, ToolError> {
    ctx.progress("Đang trích xuất metadata từ HTML...");
    let meta = extract_metadata(html);
    Ok(host_tool_outcome(
        ctx,
        serde_json::to_string_pretty(&meta).unwrap_or_default(),
        json!({"url": url}),
    ))
}

pub(super) fn article(
    ctx: &ToolContext,
    _args: &Value,
    url: &str,
    html: &str,
    _from_cache: bool,
) -> Result<ToolOutcome, ToolError> {
    ctx.progress("Đang bóc tách nội dung bài viết từ HTML...");
    let article = extract_article(html);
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
        ctx,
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

pub(super) fn feed(
    ctx: &ToolContext,
    args: &Value,
    url: &str,
    html: &str,
    _from_cache: bool,
) -> Result<ToolOutcome, ToolError> {
    ctx.progress("Đang trích xuất danh sách bài viết từ trang chuyên mục...");
    let limit = args
        .get("limit")
        .and_then(Value::as_u64)
        .unwrap_or(10)
        .clamp(1, 30) as usize;
    let items = extract_feed_items(html, url, limit);
    Ok(host_tool_outcome(
        ctx,
        serde_json::to_string_pretty(&json!({
            "url": url,
            "count": items.len(),
            "items": items
        }))
        .unwrap_or_default(),
        json!({"url": url, "count": items.len()}),
    ))
}

pub(super) fn links(
    ctx: &ToolContext,
    args: &Value,
    url: &str,
    html: &str,
    _from_cache: bool,
) -> Result<ToolOutcome, ToolError> {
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
    let links = extract_links(html, url, article_only, limit);
    Ok(host_tool_outcome(
        ctx,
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

pub(super) fn select_elements(
    ctx: &ToolContext,
    args: &Value,
    url: &str,
    html: &str,
    _from_cache: bool,
) -> Result<ToolOutcome, ToolError> {
    let tag = str_arg(args, "tag")?.to_ascii_lowercase();
    let filter = args
        .get("attr_contains")
        .and_then(Value::as_str)
        .map(|s| s.to_ascii_lowercase());
    let limit = args
        .get("limit")
        .and_then(Value::as_u64)
        .unwrap_or(15)
        .clamp(1, 30) as usize;
    let cleaned = clean_noise_tags(html);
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
        ctx,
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
