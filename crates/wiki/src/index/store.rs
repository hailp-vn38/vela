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
pub(crate) fn is_system_page(rel_path: &str) -> bool {
    matches!(rel_path, "wiki/index.md" | "wiki/log.md")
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

pub(crate) fn remove_document(conn: &Connection, rel_path: &str) -> Result<(), WikiError> {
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
    let tx = conn.unchecked_transaction()?;
    remove_document(&tx, file.rel_path)?;
    tx.execute(
        "INSERT INTO documents (rel_path, collection, title, raw_body, content_hash, byte_size, mtime_ms)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            file.rel_path,
            collection_of(file.rel_path),
            parsed.title,
            parsed.frontmatter.body,
            file.content_hash,
            file.content.len() as i64,
            file.mtime_ms,
        ],
    )?;
    let id = tx.last_insert_rowid();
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
    tx.commit()?;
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
