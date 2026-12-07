//! What the Admin JSON needs to know about a page that `wiki::Page` does not carry itself.

use ::wiki::{Page, parse_frontmatter};
use serde_json::{Map, Value};

pub(in crate::app::admin) struct PageInfo {
    pub path: String,
    /// Short content-derived id, stable while the page is unchanged.
    pub docid: String,
    pub title: String,
    pub tags: Vec<String>,
    pub metadata: Map<String, Value>,
    pub source_ref: Option<String>,
    pub byte_size: usize,
    pub sha256: String,
}

pub(in crate::app::admin) fn page_info(page: &Page) -> PageInfo {
    let parsed = parse_frontmatter(&page.content);
    let title = parsed
        .title
        .clone()
        .or_else(|| {
            parsed
                .body
                .lines()
                .find_map(|line| line.strip_prefix("# ").map(|t| t.trim().to_owned()))
        })
        .unwrap_or_else(|| {
            std::path::Path::new(&page.path)
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default()
        });
    PageInfo {
        path: page.path.clone(),
        docid: format!("#{}", page.revision.0.chars().take(6).collect::<String>()),
        title,
        tags: parsed.tags,
        metadata: parsed.json_map.unwrap_or_default(),
        source_ref: parsed.source_file,
        byte_size: page.content.len(),
        sha256: page.revision.0.clone(),
    }
}

/// Vault path of an Admin id: bare ids are wiki pages, `.md` is added when missing.
pub(in crate::app::admin) fn vault_path(id: &str) -> String {
    let id = id.trim().trim_start_matches('/');
    let mut path = if id.starts_with("wiki/") || id.starts_with("sources/") {
        id.to_owned()
    } else {
        format!("wiki/{id}")
    };
    if !path.to_lowercase().ends_with(".md") {
        path.push_str(".md");
    }
    path
}
