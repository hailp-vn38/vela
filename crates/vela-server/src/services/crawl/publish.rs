use jiff::tz::TimeZone;
use scraper::{Html, Selector, node::Node};
use sha2::{Digest, Sha256};
use url::Url;
use web_crawl::normalize_url;
use wiki::Wiki;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublishedPage {
    pub wiki_path: String,
}

#[derive(Debug, thiserror::Error)]
pub enum PublishError {
    #[error("wiki source write failed")]
    Write,
}

#[allow(clippy::too_many_arguments)]
pub async fn write_page(
    wiki: &Wiki,
    flow_id: &str,
    timezone: &str,
    url: &Url,
    html: &str,
    selector: Option<&str>,
    content_hash: &[u8; 32],
    authenticated: bool,
) -> Result<PublishedPage, PublishError> {
    let path = wiki_path(flow_id, url);

    let markdown = html_to_markdown(html, selector);
    let timezone = TimeZone::get(timezone).unwrap_or(TimeZone::UTC);
    let now = jiff::Timestamp::now();
    let fetched_at = now.display_with_offset(timezone.to_offset(now)).to_string();
    let body = format!(
        "---\nsource_url: {}\ncrawl_flow: {}\nfetched_at: {}\ncontent_hash: {}\nauthenticated: {}\n---\n\n{}\n",
        yaml_string(url.as_str()),
        yaml_string(flow_id),
        yaml_string(&fetched_at),
        hex(content_hash),
        authenticated,
        markdown.trim(),
    );
    let wiki = wiki.clone();
    let vault_path = format!("sources/{path}");
    tokio::task::spawn_blocking(move || wiki.files().write(&vault_path, &body, None))
        .await
        .map_err(|_| PublishError::Write)?
        .map_err(|_| PublishError::Write)?;

    Ok(PublishedPage { wiki_path: path })
}

pub fn wiki_path(flow_id: &str, url: &Url) -> String {
    let normalized = normalize_url(url);
    let digest = Sha256::digest(normalized.as_str().as_bytes());
    let hash8 = hex(&digest[..4]);
    let slug = url
        .path_segments()
        .and_then(Iterator::last)
        .filter(|segment| !segment.is_empty())
        .unwrap_or("page");
    let slug = slugify(slug);
    format!("crawl/{flow_id}/{slug}-{hash8}.md")
}

fn slugify(segment: &str) -> String {
    let mut slug = String::new();
    let mut separator = false;
    for byte in segment.bytes() {
        if byte.is_ascii_alphanumeric() {
            if separator && !slug.is_empty() {
                slug.push('-');
            }
            slug.push((byte as char).to_ascii_lowercase());
            separator = false;
        } else {
            separator = true;
        }
    }
    if slug.is_empty() { "page".into() } else { slug }
}

fn html_to_markdown(html: &str, selector: Option<&str>) -> String {
    let document = Html::parse_document(html);
    let selected = selector
        .and_then(|value| Selector::parse(value).ok())
        .and_then(|selector| document.select(&selector).next())
        .or_else(|| {
            ["main", "article", "body"]
                .into_iter()
                .filter_map(|value| Selector::parse(value).ok())
                .find_map(|selector| document.select(&selector).next())
        })
        .unwrap_or_else(|| document.root_element());
    render_node(selected.id(), &document, 0).trim().to_owned()
}

/// Nesting deeper than this is rendered as plain text, so hostile markup cannot exhaust the stack.
const MAX_RENDER_DEPTH: usize = 128;

fn render_node(node_id: ego_tree::NodeId, document: &Html, depth: usize) -> String {
    let Some(node) = document.tree.get(node_id) else {
        return String::new();
    };
    if depth >= MAX_RENDER_DEPTH {
        return plain_text(node);
    }
    match node.value() {
        Node::Text(text) => text.to_string(),
        Node::Element(element) => {
            let tag = element.name();
            if matches!(tag, "script" | "style" | "noscript") {
                return String::new();
            }
            let children = node
                .children()
                .map(|child| render_node(child.id(), document, depth + 1))
                .collect::<String>();
            let trimmed = children.trim();
            match tag {
                "h1" => format!("# {trimmed}\n\n"),
                "h2" => format!("## {trimmed}\n\n"),
                "h3" => format!("### {trimmed}\n\n"),
                "h4" | "h5" | "h6" => format!("#### {trimmed}\n\n"),
                "p" | "div" | "section" | "article" | "main" | "header" | "footer" => {
                    format!("{trimmed}\n\n")
                }
                "br" => "\n".into(),
                "hr" => "\n---\n\n".into(),
                "strong" | "b" => format!("**{trimmed}**"),
                "em" | "i" => format!("*{trimmed}*"),
                "code" => format!("`{trimmed}`"),
                "pre" => format!("\n```\n{}\n```\n\n", children.trim()),
                "a" => {
                    let href = element.attr("href").unwrap_or_default();
                    if href.is_empty() {
                        trimmed.to_owned()
                    } else {
                        format!("[{trimmed}]({href})")
                    }
                }
                "li" => format!("- {trimmed}\n"),
                "ul" | "ol" | "blockquote" => format!("\n{trimmed}\n\n"),
                "img" => element
                    .attr("alt")
                    .map(|alt| format!("![{alt}]({})", element.attr("src").unwrap_or_default()))
                    .unwrap_or_default(),
                _ => children,
            }
        }
        _ => node
            .children()
            .map(|child| render_node(child.id(), document, depth + 1))
            .collect(),
    }
}

/// Iterative text collection for subtrees past `MAX_RENDER_DEPTH`.
fn plain_text(root: ego_tree::NodeRef<'_, Node>) -> String {
    let mut text = String::new();
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        match node.value() {
            Node::Element(element) if matches!(element.name(), "script" | "style" | "noscript") => {
                continue;
            }
            Node::Text(value) => {
                text.push_str(value);
                text.push(' ');
            }
            _ => {}
        }
        stack.extend(node.children().rev());
    }
    text
}

fn yaml_string(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".into())
}

fn hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

#[cfg(test)]
#[path = "publish/tests.rs"]
mod tests;
