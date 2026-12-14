//! Writing one document (or its removal) into the index.

use crate::WikiError;
use crate::markdown::{
    ChunkConfig, TypedMetaValue, fold_vietnamese, parse_markdown_document, smart_chunk_markdown,
};
use rusqlite::{Connection, params};

/// Lowercase text with Vietnamese diacritics folded, for the FTS columns and queries.
pub(crate) fn fold_text(text: &str) -> String {
    text.chars()
        .map(fold_vietnamese)
        .flat_map(char::to_lowercase)
        .collect()
}

/// `index.md` and `log.md` are generated catalogs, not knowledge: they stay out of search.
/// Generated pages: indexed for links and frontmatter, but kept out of search and embedding.
const SYSTEM_PAGES: [&str; 2] = ["wiki/index.md", "wiki/log.md"];

pub(crate) fn is_system_page(rel_path: &str) -> bool {
    SYSTEM_PAGES.contains(&rel_path)
}

/// `SYSTEM_PAGES` as an SQL list, for `rel_path NOT IN (...)`.
pub(crate) fn system_pages_sql() -> String {
    let quoted: Vec<String> = SYSTEM_PAGES
        .iter()
        .map(|path| format!("'{path}'"))
        .collect();
    format!("({})", quoted.join(", "))
}

fn collection_of(rel_path: &str) -> &'static str {
    if rel_path.starts_with("sources/") {
        "sources"
    } else {
        "wiki"
    }
}

pub(crate) struct FileState<'a> {
    pub rel_path: &'a str,
    pub content: &'a str,
    pub content_hash: &'a str,
    pub mtime_ms: i64,
}

fn delete_document_rows(conn: &Connection, rel_path: &str) -> Result<bool, WikiError> {
    let id: Option<i64> = conn
        .query_row(
            "SELECT id FROM documents WHERE rel_path = ?1",
            [rel_path],
            |row| row.get(0),
        )
        .ok();
    if let Some(id) = id {
        conn.execute("DELETE FROM documents_fts WHERE rowid = ?1", [id])?;
        conn.execute("DELETE FROM documents WHERE id = ?1", [id])?;
    }
    Ok(id.is_some())
}

fn advance_generation(conn: &Connection) -> Result<(), WikiError> {
    conn.execute(
        "UPDATE meta SET value = CAST(value AS INTEGER) + 1 WHERE key = 'generation'",
        [],
    )?;
    Ok(())
}

pub(crate) fn remove_document(conn: &Connection, rel_path: &str) -> Result<(), WikiError> {
    let tx = conn.unchecked_transaction()?;
    if delete_document_rows(&tx, rel_path)? {
        advance_generation(&tx)?;
    }
    tx.commit()?;
    Ok(())
}

pub(crate) fn upsert_document(conn: &Connection, file: &FileState<'_>) -> Result<(), WikiError> {
    let stem = file
        .rel_path
        .rsplit('/')
        .next()
        .and_then(|name| name.strip_suffix(".md"))
        .unwrap_or("untitled");
    let parsed = parse_markdown_document(file.content, stem);
    let system_page = is_system_page(file.rel_path);
    let frontmatter_json = parsed
        .frontmatter
        .json_map
        .as_ref()
        .map(|map| serde_json::Value::Object(map.clone()).to_string());
    let tags = serde_json::Value::Array(
        parsed
            .tags
            .iter()
            .cloned()
            .map(serde_json::Value::String)
            .collect(),
    )
    .to_string();
    let frontmatter_tags = serde_json::Value::Array(
        parsed
            .frontmatter
            .tags
            .iter()
            .cloned()
            .map(serde_json::Value::String)
            .collect(),
    )
    .to_string();
    let tx = conn.unchecked_transaction()?;
    delete_document_rows(&tx, file.rel_path)?;
    tx.execute(
        "INSERT INTO documents (rel_path, collection, title, raw_body, content_hash, byte_size, mtime_ms,
                               needs_embedding, frontmatter_json, raw_yaml, tags, frontmatter_tags)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        params![
            file.rel_path,
            collection_of(file.rel_path),
            parsed.title,
            parsed.frontmatter.body,
            file.content_hash,
            file.content.len() as i64,
            file.mtime_ms,
            (!system_page) as i64,
            frontmatter_json,
            parsed.frontmatter.raw_yaml,
            tags,
            frontmatter_tags,
        ],
    )?;
    let id = tx.last_insert_rowid();
    for link in &parsed.links {
        tx.execute(
            "INSERT INTO document_links
             (document_id, raw_target, target_path_spec, target_heading, display_alias, link_type, line_number)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                id,
                link.raw_target,
                link.target_path_spec,
                link.target_heading,
                link.display_alias,
                link.link_type.as_str(),
                link.line_number as i64,
            ],
        )?;
    }
    if !system_page {
        index_search_and_chunks(&tx, id, &parsed)?;
    }
    advance_generation(&tx)?;
    tx.commit()?;
    Ok(())
}

fn index_search_and_chunks(
    tx: &rusqlite::Transaction<'_>,
    id: i64,
    parsed: &crate::markdown::ParsedMarkdownDoc,
) -> Result<(), WikiError> {
    let headings: Vec<&str> = parsed.headings.iter().map(|h| h.text.as_str()).collect();
    tx.execute(
        "INSERT INTO documents_fts (rowid, title, headings, body, tags) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            id,
            fold_text(&parsed.title),
            fold_text(&headings.join(" ")),
            fold_text(&parsed.frontmatter.body),
            fold_text(&parsed.tags.join(" ")),
        ],
    )?;
    let chunks = smart_chunk_markdown(
        &parsed.frontmatter.body,
        &parsed.title,
        parsed.frontmatter.frontmatter_lines,
        &ChunkConfig::default(),
    );
    for chunk in &chunks {
        tx.execute(
            "INSERT INTO content_chunks (document_id, seq, start_line, heading_context, chunk_text, formatted_text)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                id,
                chunk.seq as i64,
                chunk.start_line as i64,
                chunk.heading_context,
                chunk.chunk_text,
                chunk.formatted_text,
            ],
        )?;
    }
    for (key, value) in &parsed.frontmatter.qmd_metadata {
        for text in meta_texts(value) {
            tx.execute(
                "INSERT INTO document_metadata (document_id, meta_key, value_type, val_str_ci)
                 VALUES (?1, ?2, ?3, ?4)",
                params![id, key, value.value_type(), text.to_lowercase()],
            )?;
        }
    }
    Ok(())
}

fn meta_texts(value: &TypedMetaValue) -> Vec<String> {
    match value {
        TypedMetaValue::String(v) => vec![v.clone()],
        TypedMetaValue::Number(v) => vec![v.to_string()],
        TypedMetaValue::Bool(v) => vec![v.to_string()],
        TypedMetaValue::StringArray(v) => v.clone(),
        TypedMetaValue::NumberArray(v) => v.iter().map(f64::to_string).collect(),
        TypedMetaValue::BoolArray(v) => v.iter().map(bool::to_string).collect(),
    }
}
