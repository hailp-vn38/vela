//! SQLite schema, scalar functions and the schema-version guard.

use crate::WikiError;
use rusqlite::Connection;
use rusqlite::functions::FunctionFlags;
use std::path::Path;

/// Bump when the index layout changes; a different stored version rebuilds the file.
pub(crate) const INDEX_SCHEMA_VERSION: u32 = 2;

const DDL: &str = "
CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
INSERT OR IGNORE INTO meta (key, value) VALUES ('generation', '0');

CREATE TABLE IF NOT EXISTS documents (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    rel_path TEXT NOT NULL UNIQUE,
    collection TEXT NOT NULL,
    title TEXT NOT NULL,
    raw_body TEXT NOT NULL,
    content_hash TEXT NOT NULL,
    byte_size INTEGER NOT NULL,
    mtime_ms INTEGER NOT NULL,
    needs_embedding INTEGER NOT NULL DEFAULT 1,
    frontmatter_json TEXT,
    raw_yaml TEXT,
    tags TEXT NOT NULL DEFAULT '[]',
    frontmatter_tags TEXT NOT NULL DEFAULT '[]'
);
CREATE INDEX IF NOT EXISTS idx_docs_collection ON documents(collection);

CREATE TABLE IF NOT EXISTS document_links (
    document_id INTEGER NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
    raw_target TEXT NOT NULL,
    target_path_spec TEXT NOT NULL,
    target_heading TEXT,
    display_alias TEXT,
    link_type TEXT NOT NULL,
    line_number INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_document_links_doc ON document_links(document_id);

CREATE VIRTUAL TABLE IF NOT EXISTS documents_fts USING fts5(
    title, headings, body, tags,
    tokenize = 'unicode61 remove_diacritics 2'
);

CREATE TABLE IF NOT EXISTS content_chunks (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    document_id INTEGER NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
    seq INTEGER NOT NULL,
    start_line INTEGER NOT NULL,
    heading_context TEXT NOT NULL DEFAULT '',
    chunk_text TEXT NOT NULL,
    formatted_text TEXT NOT NULL,
    UNIQUE(document_id, seq)
);
CREATE INDEX IF NOT EXISTS idx_chunks_doc ON content_chunks(document_id);

CREATE TABLE IF NOT EXISTS chunk_vectors (
    chunk_id INTEGER PRIMARY KEY REFERENCES content_chunks(id) ON DELETE CASCADE,
    document_id INTEGER NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
    dimensions INTEGER NOT NULL,
    embedding_blob BLOB NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_vectors_doc ON chunk_vectors(document_id);

CREATE TABLE IF NOT EXISTS document_metadata (
    document_id INTEGER NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
    meta_key TEXT NOT NULL,
    value_type TEXT NOT NULL,
    val_str_ci TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_meta_key_val ON document_metadata(meta_key, val_str_ci);
CREATE INDEX IF NOT EXISTS idx_meta_doc ON document_metadata(document_id);
";

/// Open the index file, discarding it first when its schema version differs.
pub(crate) fn open_connection(path: &Path) -> Result<Connection, WikiError> {
    let mut conn = Connection::open(path)?;
    let stored: u32 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if stored != 0 && stored != INDEX_SCHEMA_VERSION {
        drop(conn);
        for suffix in ["", "-wal", "-shm"] {
            let mut file = path.as_os_str().to_owned();
            file.push(suffix);
            let _ = std::fs::remove_file(file);
        }
        conn = Connection::open(path)?;
    }
    conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON;")?;
    conn.execute_batch(DDL)?;
    if stored != INDEX_SCHEMA_VERSION {
        conn.execute_batch(&format!("PRAGMA user_version = {INDEX_SCHEMA_VERSION};"))?;
    }
    register_vector_functions(&conn)?;
    register_text_functions(&conn)?;
    Ok(conn)
}

pub(crate) fn encode_f32_blob(vector: &[f32]) -> Vec<u8> {
    vector.iter().flat_map(|v| v.to_le_bytes()).collect()
}

fn cosine_similarity(a: &[u8], b: &[u8]) -> f32 {
    if a.len() != b.len() || a.len() < 4 {
        return 0.0;
    }
    let (mut dot, mut norm_a, mut norm_b) = (0.0f32, 0.0f32, 0.0f32);
    for (x, y) in a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0.iter()) {
        let x = f32::from_le_bytes(*x);
        let y = f32::from_le_bytes(*y);
        dot += x * y;
        norm_a += x * x;
        norm_b += y * y;
    }
    let denom = norm_a.sqrt() * norm_b.sqrt();
    if denom <= f32::EPSILON {
        0.0
    } else {
        (dot / denom).clamp(-1.0, 1.0)
    }
}

fn register_text_functions(conn: &Connection) -> Result<(), WikiError> {
    conn.create_scalar_function(
        "wiki_first_prose_snippet",
        1,
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
        |ctx| {
            let body: String = ctx.get(0)?;
            Ok(super::first_prose_snippet(&body))
        },
    )?;
    Ok(())
}

fn register_vector_functions(conn: &Connection) -> Result<(), WikiError> {
    conn.create_scalar_function(
        "vec_cosine_sim",
        2,
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
        |ctx| {
            let (a, b) = (ctx.get_raw(0).as_blob()?, ctx.get_raw(1).as_blob()?);
            Ok(f64::from(cosine_similarity(a, b)))
        },
    )?;
    Ok(())
}
