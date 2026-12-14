//! An indexed snapshot of every Markdown document in the vault, shared by
//! `graph` and `maintain`.

use crate::WikiError;
use crate::index::read_generation;
use crate::markdown::{
    ExtractedLink, ExtractedLinkType, FrontmatterFields, derive_frontmatter_fields,
};
use crate::vault::Files;
use rusqlite::Connection;
use serde_json::{Map, Value};
use std::collections::HashMap;

pub(crate) struct Doc {
    /// Vault-relative path, e.g. `wiki/entities/rust.md`.
    pub path: String,
    /// Path inside its scope folder, e.g. `entities/rust.md`.
    pub scoped: String,
    pub is_wiki: bool,
    pub mtime_ms: i64,
    pub title: String,
    pub tags: Vec<String>,
    pub frontmatter_tags: Vec<String>,
    pub links: Vec<ExtractedLink>,
    pub json_map: Option<Map<String, Value>>,
    pub raw_yaml: Option<String>,
    pub aliases: Vec<String>,
    pub category_value: Option<String>,
    pub source_file: Option<String>,
    /// Loaded only for callers that inspect document prose.
    pub body: Option<String>,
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
        if let Some(category) = &self.category_value {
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
        if let Some(raw) = self.source_file.as_deref() {
            return Some(clean_wikilink_path(raw));
        }
        self.scoped
            .strip_prefix("sources/")
            .map(|rest| format!("sources/{rest}"))
    }

    pub(crate) fn frontmatter_str(&self, key: &str) -> Option<String> {
        match self.json_map.as_ref()?.get(key)? {
            Value::String(text) => Some(text.clone()),
            Value::Number(number) => Some(number.to_string()),
            Value::Bool(flag) => Some(flag.to_string()),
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
    /// Index generation the documents were read at.
    pub generation: i64,
}

impl Corpus {
    pub(crate) fn load(files: &Files<'_>) -> Result<Self, WikiError> {
        files.index().sync()?;
        Self::load_synced(files, false)
    }

    pub(crate) fn load_with_body(files: &Files<'_>) -> Result<Self, WikiError> {
        files.index().sync()?;
        Self::load_synced(files, true)
    }

    /// Read the index as it stands, for a caller that has just run `Index::sync`.
    pub(crate) fn load_without_sync(files: &Files<'_>) -> Result<Self, WikiError> {
        Self::load_synced(files, false)
    }

    fn load_synced(files: &Files<'_>, include_body: bool) -> Result<Self, WikiError> {
        let conn = files.index().conn()?;
        // One read transaction, so another process writing `wiki.sqlite` between the
        // queries cannot leave links that point at documents this read did not see.
        let tx = conn.unchecked_transaction()?;
        let generation = read_generation(&tx)?;
        let documents = load_documents(&tx, include_body)?;
        let links = load_links(&tx)?;
        tx.commit()?;
        drop(conn);

        let mut docs = Vec::with_capacity(documents.len());
        let mut positions = HashMap::with_capacity(documents.len());
        for document in documents {
            let is_wiki = match document.collection.as_str() {
                "wiki" => true,
                "sources" => false,
                other => {
                    return Err(WikiError::Index(format!(
                        "unknown indexed collection `{other}`"
                    )));
                }
            };
            let scoped = if is_wiki {
                document.path.strip_prefix("wiki/")
            } else {
                document.path.strip_prefix("sources/")
            }
            .unwrap_or(&document.path)
            .to_string();
            let json_map = document
                .frontmatter_json
                .as_deref()
                .map(|raw| parse_json_map(raw, &document.path))
                .transpose()?;
            let frontmatter: FrontmatterFields = json_map
                .as_ref()
                .map(derive_frontmatter_fields)
                .unwrap_or_default();
            let position = docs.len();
            positions.insert(document.id, position);
            docs.push(Doc {
                path: document.path.clone(),
                scoped,
                is_wiki,
                mtime_ms: document.mtime_ms,
                title: document.title,
                tags: parse_json_strings(&document.tags, "tags", &document.path)?,
                frontmatter_tags: parse_json_strings(
                    &document.frontmatter_tags,
                    "frontmatter_tags",
                    &document.path,
                )?,
                links: Vec::new(),
                json_map,
                raw_yaml: document.raw_yaml,
                aliases: frontmatter.aliases,
                category_value: frontmatter.category,
                source_file: frontmatter.source_file,
                body: document.raw_body,
            });
        }

        for link in links {
            let Some(&position) = positions.get(&link.document_id) else {
                return Err(WikiError::Index(format!(
                    "document link references missing document {}",
                    link.document_id
                )));
            };
            let path = docs[position].path.as_str();
            let line_number = usize::try_from(link.line_number).map_err(|_| {
                WikiError::Index(format!(
                    "invalid link line number {} in {path}",
                    link.line_number,
                ))
            })?;
            docs[position].links.push(ExtractedLink {
                raw_target: link.raw_target,
                target_path_spec: link.target_path_spec,
                target_heading: link.target_heading,
                display_alias: link.display_alias,
                link_type: link_type(&link.link_type)?,
                line_number,
            });
        }

        Ok(Self { docs, generation })
    }
}

struct IndexedDocument {
    id: i64,
    path: String,
    collection: String,
    title: String,
    tags: String,
    frontmatter_tags: String,
    frontmatter_json: Option<String>,
    raw_yaml: Option<String>,
    mtime_ms: i64,
    raw_body: Option<String>,
}

fn load_documents(
    conn: &Connection,
    include_body: bool,
) -> Result<Vec<IndexedDocument>, WikiError> {
    let body_column = if include_body { "raw_body" } else { "NULL" };
    let sql = format!(
        "SELECT id, rel_path, collection, title, tags, frontmatter_tags,
                frontmatter_json, raw_yaml, mtime_ms, {body_column}
         FROM documents ORDER BY rel_path"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([], |row| {
        Ok(IndexedDocument {
            id: row.get(0)?,
            path: row.get(1)?,
            collection: row.get(2)?,
            title: row.get(3)?,
            tags: row.get(4)?,
            frontmatter_tags: row.get(5)?,
            frontmatter_json: row.get(6)?,
            raw_yaml: row.get(7)?,
            mtime_ms: row.get(8)?,
            raw_body: row.get(9)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

struct IndexedLink {
    document_id: i64,
    raw_target: String,
    target_path_spec: String,
    target_heading: Option<String>,
    display_alias: Option<String>,
    link_type: String,
    line_number: i64,
}

fn load_links(conn: &Connection) -> Result<Vec<IndexedLink>, WikiError> {
    let mut stmt = conn.prepare(
        "SELECT document_id, raw_target, target_path_spec, target_heading, display_alias,
                link_type, line_number
         FROM document_links ORDER BY document_id, line_number, rowid",
    )?;
    let rows = stmt.query_map([], |row| {
        Ok(IndexedLink {
            document_id: row.get(0)?,
            raw_target: row.get(1)?,
            target_path_spec: row.get(2)?,
            target_heading: row.get(3)?,
            display_alias: row.get(4)?,
            link_type: row.get(5)?,
            line_number: row.get(6)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

fn parse_json_map(raw: &str, path: &str) -> Result<Map<String, Value>, WikiError> {
    serde_json::from_str(raw)
        .map_err(|error| WikiError::Index(format!("invalid frontmatter JSON in {path}: {error}")))
}

fn parse_json_strings(raw: &str, column: &str, path: &str) -> Result<Vec<String>, WikiError> {
    serde_json::from_str(raw)
        .map_err(|error| WikiError::Index(format!("invalid {column} JSON in {path}: {error}")))
}

fn link_type(value: &str) -> Result<ExtractedLinkType, WikiError> {
    match value {
        "wikilink" => Ok(ExtractedLinkType::WikiLink),
        "embed" => Ok(ExtractedLinkType::Embed),
        "markdown" => Ok(ExtractedLinkType::Markdown),
        other => Err(WikiError::Index(format!(
            "unknown indexed link type `{other}`"
        ))),
    }
}
