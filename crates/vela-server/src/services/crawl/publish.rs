use std::path::PathBuf;

use llm_wiki::WikiEngine;
use scraper::{Html, Selector, node::Node};
use sha2::{Digest, Sha256};
use url::Url;
use web_crawl::normalize_url;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublishedPage {
    pub wiki_path: String,
    pub absolute_path: PathBuf,
}

#[derive(Debug, thiserror::Error)]
pub enum PublishError {
    #[error("wiki source path is unavailable")]
    Path,
    #[error("wiki source write failed")]
    Write,
}

pub async fn write_page(
    engine: &WikiEngine,
    flow_id: &str,
    timezone: &str,
    url: &Url,
    html: &str,
    selector: Option<&str>,
    content_hash: &[u8; 32],
    authenticated: bool,
) -> Result<PublishedPage, PublishError> {
    let path = wiki_path(flow_id, url);
    let absolute_path = engine.config().sources_dir().join(&path);
    let parent = absolute_path.parent().ok_or(PublishError::Path)?;
    tokio::fs::create_dir_all(parent)
        .await
        .map_err(|_| PublishError::Write)?;

    let markdown = html_to_markdown(html, selector);
    let timezone = timezone.parse::<chrono_tz::Tz>().unwrap_or(chrono_tz::UTC);
    let fetched_at = chrono::Utc::now().with_timezone(&timezone).to_rfc3339();
    let body = format!(
        "---\nsource_url: {}\ncrawl_flow: {}\nfetched_at: {}\ncontent_hash: {}\nauthenticated: {}\n---\n\n{}\n",
        yaml_string(url.as_str()),
        yaml_string(flow_id),
        yaml_string(&fetched_at),
        hex(content_hash),
        authenticated,
        markdown.trim(),
    );
    let temp_path = parent.join(format!(".crawl-{}.tmp", uuid::Uuid::new_v4()));
    let result = async {
        tokio::fs::write(&temp_path, body)
            .await
            .map_err(|_| PublishError::Write)?;
        tokio::fs::rename(&temp_path, &absolute_path)
            .await
            .map_err(|_| PublishError::Write)?;
        Ok::<_, PublishError>(())
    }
    .await;
    if result.is_err() {
        let _ = tokio::fs::remove_file(temp_path).await;
    }
    result?;

    Ok(PublishedPage {
        wiki_path: path,
        absolute_path,
    })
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
    render_node(selected.id(), &document).trim().to_owned()
}

fn render_node(node_id: ego_tree::NodeId, document: &Html) -> String {
    let Some(node) = document.tree.get(node_id) else {
        return String::new();
    };
    match node.value() {
        Node::Text(text) => text.to_string(),
        Node::Element(element) => {
            let tag = element.name();
            if matches!(tag, "script" | "style" | "noscript") {
                return String::new();
            }
            let children = node
                .children()
                .map(|child| render_node(child.id(), document))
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
            .map(|child| render_node(child.id(), document))
            .collect(),
    }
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
mod tests {
    use super::*;
    fn temp_engine() -> (WikiEngine, PathBuf) {
        let root = std::env::temp_dir().join(format!("crawl-publish-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let engine = WikiEngine::open(&root).unwrap();
        (engine, root)
    }

    #[test]
    fn url_path_is_stable_and_scoped() {
        let first = Url::parse("https://example.test/news/hello-world?source=x").unwrap();
        let second = Url::parse("https://example.test/news/hello-world?source=y").unwrap();
        let path = wiki_path("example-flow", &first);
        assert_eq!(path, wiki_path("example-flow", &first));
        assert!(path.starts_with("crawl/example-flow/hello-world-"));
        assert_ne!(path, wiki_path("example-flow", &second));
    }

    #[tokio::test]
    async fn publish_converts_selected_content_and_atomically_writes_frontmatter() {
        let (engine, temp) = temp_engine();
        let url = Url::parse("https://example.test/news/hello").unwrap();
        let hash = [0xab; 32];
        let published = write_page(
            &engine,
            "example-flow",
            "Asia/Ho_Chi_Minh",
            &url,
            "<body><main><h1>Title</h1><p>Hello <strong>world</strong>.</p><script>secret()</script></main><aside>outside</aside></body>",
            None,
            &hash,
            false,
        )
        .await
        .unwrap();
        let body = tokio::fs::read_to_string(&published.absolute_path)
            .await
            .unwrap();
        assert!(body.contains("source_url: \"https://example.test/news/hello\""));
        assert!(body.contains("crawl_flow: \"example-flow\""));
        assert!(body.contains("authenticated: false"));
        assert!(body.contains("+07:00"));
        assert!(body.contains("# Title"));
        assert!(body.contains("Hello **world**."));
        assert!(!body.contains("secret()"));
        assert!(!body.contains("outside"));
        let entries = std::fs::read_dir(temp.join("sources/crawl/example-flow"))
            .unwrap()
            .filter_map(Result::ok)
            .map(|entry| entry.file_name())
            .collect::<Vec<_>>();
        assert_eq!(entries.len(), 1);
        assert!(!entries[0].to_string_lossy().starts_with('.'));
        drop(engine);
        let _ = std::fs::remove_dir_all(temp);
    }
}
