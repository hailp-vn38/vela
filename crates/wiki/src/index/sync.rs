//! Keeping FTS rows in step with files on disk.

use super::Index;
use super::store::{FileState, is_system_page, remove_document, upsert_document};
use crate::WikiError;
use crate::vault::Revision;
use std::collections::HashMap;
use std::path::Path;
use std::time::UNIX_EPOCH;

fn mtime_ms(metadata: &std::fs::Metadata) -> i64 {
    metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_millis() as i64)
}

fn collect(dir: &Path, root: &Path, out: &mut Vec<(String, i64, u64)>) -> Result<(), WikiError> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Ok(());
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        if metadata.is_dir() {
            collect(&path, root, out)?;
        } else if metadata.is_file() && name.ends_with(".md") {
            let relative = path.strip_prefix(root).unwrap_or(&path);
            let rel = relative.to_string_lossy().replace('\\', "/");
            if !is_system_page(&rel) {
                out.push((rel, mtime_ms(&metadata), metadata.len()));
            }
        }
    }
    Ok(())
}

impl Index {
    /// Index files whose mtime or size differ from the stored row and drop
    /// rows whose file is gone. Never calls the embedder.
    pub(crate) fn sync(&self) -> Result<(), WikiError> {
        let mut on_disk = Vec::new();
        for folder in ["sources", "wiki"] {
            collect(&self.root.join(folder), &self.root, &mut on_disk)?;
        }
        let conn = self.conn()?;
        let mut stmt = conn.prepare("SELECT rel_path, mtime_ms, byte_size FROM documents")?;
        let stored: HashMap<String, (i64, i64)> = stmt
            .query_map([], |row| Ok((row.get(0)?, (row.get(1)?, row.get(2)?))))?
            .collect::<Result<_, _>>()?;
        drop(stmt);
        for (rel, mtime, size) in &on_disk {
            if stored.get(rel) == Some(&(*mtime, *size as i64)) {
                continue;
            }
            self.index_from_disk(&conn, rel)?;
        }
        for rel in stored.keys() {
            if !on_disk.iter().any(|(path, _, _)| path == rel) {
                remove_document(&conn, rel)?;
            }
        }
        Ok(())
    }

    /// Re-read exactly these vault-relative paths; a missing file loses its rows.
    pub(crate) fn reindex_paths(&self, paths: &[String]) -> Result<(), WikiError> {
        let conn = self.conn()?;
        for rel in paths {
            self.index_from_disk(&conn, rel)?;
        }
        Ok(())
    }

    fn index_from_disk(&self, conn: &rusqlite::Connection, rel: &str) -> Result<(), WikiError> {
        if is_system_page(rel) {
            return remove_document(conn, rel);
        }
        let path = self.root.join(rel);
        let bytes = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return remove_document(conn, rel);
            }
            Err(error) => return Err(WikiError::io(error)),
        };
        let Ok(content) = String::from_utf8(bytes) else {
            return remove_document(conn, rel);
        };
        let hash = Revision::of(content.as_bytes()).0;
        let mtime = std::fs::metadata(&path).map_or(0, |m| mtime_ms(&m));
        let unchanged: bool = conn
            .query_row(
                "SELECT content_hash = ?2 FROM documents WHERE rel_path = ?1",
                rusqlite::params![rel, hash],
                |row| row.get(0),
            )
            .unwrap_or(false);
        if unchanged {
            conn.execute(
                "UPDATE documents SET mtime_ms = ?2 WHERE rel_path = ?1 AND mtime_ms != ?2",
                rusqlite::params![rel, mtime],
            )?;
            return Ok(());
        }
        upsert_document(
            conn,
            &FileState {
                rel_path: rel,
                content: &content,
                content_hash: &hash,
                mtime_ms: mtime,
            },
        )
    }
}
