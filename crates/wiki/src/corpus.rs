//! A parsed snapshot of every Markdown file in the vault, shared by `graph`
//! and `maintain`.

use crate::WikiError;
use crate::markdown::{ParsedMarkdownDoc, parse_markdown_document};
use crate::vault::{Files, Scope, TreeNode};
use std::path::Path;
use std::time::UNIX_EPOCH;

pub(crate) struct Doc {
    /// Vault-relative path, e.g. `wiki/entities/rust.md`.
    pub path: String,
    /// Path inside its scope folder, e.g. `entities/rust.md`.
    pub scoped: String,
    pub is_wiki: bool,
    pub mtime_ms: i64,
    pub parsed: ParsedMarkdownDoc,
}

impl Doc {
    pub(crate) fn file_name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }

    pub(crate) fn stem(&self) -> &str {
        let name = self.file_name();
        name.strip_suffix(".md").unwrap_or(name)
    }

    pub(crate) fn is_system(&self) -> bool {
        self.category() == "system"
    }

    /// Frontmatter `category`, else inferred from where the file lives.
    pub(crate) fn category(&self) -> String {
        if let Some(category) = &self.parsed.frontmatter.category {
            return category.clone();
        }
        if !self.is_wiki {
            return "raw_source".into();
        }
        let scoped = self.scoped.as_str();
        if scoped == "index.md" || scoped == "log.md" {
            "system"
        } else if scoped.starts_with("sources/") {
            "source_summary"
        } else if scoped.starts_with("entities/") {
            "entity"
        } else if scoped.starts_with("concepts/") {
            "concept"
        } else if scoped.starts_with("syntheses/") {
            "synthesis"
        } else {
            "wiki_page"
        }
        .into()
    }

    /// The raw source a wiki summary page is about.
    pub(crate) fn source_rel_path(&self) -> Option<String> {
        if !self.is_wiki {
            return None;
        }
        if let Some(raw) = self.parsed.frontmatter.source_file.as_deref() {
            return Some(clean_wikilink_path(raw));
        }
        self.scoped
            .strip_prefix("sources/")
            .map(|rest| format!("sources/{rest}"))
    }

    pub(crate) fn frontmatter_str(&self, key: &str) -> Option<String> {
        match self.parsed.frontmatter.json_map.as_ref()?.get(key)? {
            serde_json::Value::String(text) => Some(text.clone()),
            serde_json::Value::Number(number) => Some(number.to_string()),
            serde_json::Value::Bool(flag) => Some(flag.to_string()),
            _ => None,
        }
    }
}

/// `[[sources/a.md|a.md]]` becomes `sources/a.md`.
pub(crate) fn clean_wikilink_path(raw: &str) -> String {
    let trimmed = raw.trim();
    let inner = trimmed
        .strip_prefix("[[")
        .and_then(|rest| rest.strip_suffix("]]"))
        .unwrap_or(trimmed);
    let before_alias = inner.split('|').next().unwrap_or(inner);
    before_alias
        .split('#')
        .next()
        .unwrap_or(before_alias)
        .trim()
        .replace('\\', "/")
}

pub(crate) struct Corpus {
    pub docs: Vec<Doc>,
}

impl Corpus {
    pub(crate) fn load(files: &Files<'_>, root: &Path) -> Result<Self, WikiError> {
        let mut paths = Vec::new();
        collect(&files.tree(Scope::All)?, &mut paths);
        paths.sort();
        let mut docs = Vec::new();
        for path in paths {
            let Ok(page) = files.read(&path) else {
                continue; // removed or not UTF-8: not part of the knowledge base
            };
            let (is_wiki, scoped) = match path.strip_prefix("wiki/") {
                Some(rest) => (true, rest.to_string()),
                None => (false, path.trim_start_matches("sources/").to_string()),
            };
            let mtime_ms = std::fs::metadata(root.join(&path))
                .ok()
                .and_then(|meta| meta.modified().ok())
                .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |elapsed| elapsed.as_millis() as i64);
            let stem = scoped
                .rsplit('/')
                .next()
                .and_then(|name| name.strip_suffix(".md"))
                .unwrap_or("untitled");
            docs.push(Doc {
                parsed: parse_markdown_document(&page.content, stem),
                path,
                scoped,
                is_wiki,
                mtime_ms,
            });
        }
        Ok(Self { docs })
    }
}

fn collect(node: &TreeNode, out: &mut Vec<String>) {
    if node.is_directory {
        for child in &node.children {
            collect(child, out);
        }
    } else if node.path.ends_with(".md") {
        out.push(node.path.clone());
    }
}
