//! SQLite index (`wiki.sqlite`) built from the vault: FTS, chunk vectors and
//! metadata. `open` syncs FTS only; vectors come from `embed_pending`.

mod embedding;
mod schema;
mod store;
mod sync;

#[cfg(test)]
mod tests;

#[allow(unused_imports)] // Read by the schema-version test only.
pub(crate) use schema::INDEX_SCHEMA_VERSION;
pub(crate) use schema::encode_f32_blob;
pub(crate) use store::fold_text;

use crate::{EmbeddingProvider, WikiError};
use crate::vault::Scope;
use rusqlite::Connection;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use tempfile::TempDir;

pub(crate) struct Index {
    conn: Mutex<Connection>,
    root: PathBuf,
    embedder: Arc<dyn EmbeddingProvider>,
    _temp: Option<TempDir>,
}

impl Index {
    /// A writer keeps `<root>/.wiki/wiki.sqlite`; a reader indexes into a temp
    /// file that disappears on drop, so it never writes into the vault.
    pub(crate) fn open(
        root: &Path,
        writable: bool,
        embedder: Arc<dyn EmbeddingProvider>,
    ) -> Result<Self, WikiError> {
        let (path, temp) = if writable {
            let folder = root.join(".wiki");
            std::fs::create_dir_all(&folder).map_err(WikiError::io)?;
            (folder.join("wiki.sqlite"), None)
        } else {
            let temp = TempDir::new().map_err(WikiError::io)?;
            (temp.path().join("wiki.sqlite"), Some(temp))
        };
        let index = Self {
            conn: Mutex::new(schema::open_connection(&path)?),
            root: root.to_path_buf(),
            embedder,
            _temp: temp,
        };
        index.sync()?;
        Ok(index)
    }

    pub(crate) fn conn(&self) -> Result<MutexGuard<'_, Connection>, WikiError> {
        self.conn
            .lock()
            .map_err(|_| WikiError::Index("index connection poisoned".into()))
    }

    pub(crate) fn embedder(&self) -> &Arc<dyn EmbeddingProvider> {
        &self.embedder
    }

    pub(crate) fn list_paths(&self, scope: Scope, limit: usize) -> Result<Vec<String>, WikiError> {
        self.sync()?;
        let query = match scope {
            Scope::Raw => {
                "SELECT rel_path FROM documents WHERE collection = 'sources' ORDER BY rel_path LIMIT ?1"
            }
            Scope::Wiki => {
                "SELECT rel_path FROM documents WHERE collection = 'wiki' ORDER BY rel_path LIMIT ?1"
            }
            Scope::All => "SELECT rel_path FROM documents ORDER BY rel_path LIMIT ?1",
        };
        let conn = self.conn()?;
        let mut stmt = conn.prepare(query)?;
        let rows = stmt.query_map([i64::try_from(limit).unwrap_or(i64::MAX)], |row| {
            row.get::<_, String>(0)
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    #[cfg(test)]
    pub(crate) fn total_changes(&self) -> u64 {
        self.conn().map_or(0, |conn| conn.total_changes())
    }
}
