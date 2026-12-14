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

use crate::vault::Scope;
use crate::{EmbeddingProvider, WikiError};
use rusqlite::Connection;
use rusqlite::functions::FunctionFlags;
use rusqlite::params_from_iter;
use std::collections::{HashMap, HashSet};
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

    pub(crate) fn generation(&self) -> Result<i64, WikiError> {
        let conn = self.conn()?;
        let value: String = conn.query_row(
            "SELECT value FROM meta WHERE key = 'generation'",
            [],
            |row| row.get(0),
        )?;
        value
            .parse()
            .map_err(|error| WikiError::Index(format!("invalid index generation: {error}")))
    }

    pub(crate) fn embedder(&self) -> &Arc<dyn EmbeddingProvider> {
        &self.embedder
    }

    /// Return only the first prose snippet for the requested indexed documents.
    pub(crate) fn prose_snippets(
        &self,
        paths: &[String],
    ) -> Result<HashMap<String, String>, WikiError> {
        if paths.is_empty() {
            return Ok(HashMap::new());
        }
        let conn = self.conn()?;
        conn.create_scalar_function(
            "wiki_first_prose_snippet",
            1,
            FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
            |context| {
                let body: String = context.get(0)?;
                Ok(first_prose_snippet(&body))
            },
        )?;

        let mut snippets = HashMap::with_capacity(paths.len());
        for chunk in paths.chunks(400) {
            let placeholders = (1..=chunk.len())
                .map(|index| format!("?{index}"))
                .collect::<Vec<_>>()
                .join(", ");
            let query = format!(
                "SELECT rel_path, wiki_first_prose_snippet(raw_body)
                 FROM documents WHERE rel_path IN ({placeholders})"
            );
            let mut statement = conn.prepare(&query)?;
            let rows = statement.query_map(params_from_iter(chunk.iter()), |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?))
            })?;
            for row in rows {
                let (path, snippet) = row?;
                if let Some(snippet) = snippet {
                    snippets.insert(path, snippet);
                }
            }
        }
        Ok(snippets)
    }

    /// Whether any requested document body contains one of the ASCII-lowered terms.
    pub(crate) fn body_contains_any(
        &self,
        paths: &[String],
        terms: &[String],
    ) -> Result<bool, WikiError> {
        if paths.is_empty() || terms.is_empty() {
            return Ok(false);
        }
        let conn = self.conn()?;
        for path_chunk in paths.chunks(400) {
            for term_chunk in terms.chunks(400) {
                let path_placeholders = (1..=path_chunk.len())
                    .map(|index| format!("?{index}"))
                    .collect::<Vec<_>>()
                    .join(", ");
                let first_term = path_chunk.len() + 1;
                let term_matches = (first_term..first_term + term_chunk.len())
                    .map(|index| format!("instr(lower(raw_body), ?{index}) > 0"))
                    .collect::<Vec<_>>()
                    .join(" OR ");
                let query = format!(
                    "SELECT EXISTS(
                         SELECT 1 FROM documents
                         WHERE rel_path IN ({path_placeholders})
                           AND ({term_matches})
                     )"
                );
                let matched: bool = conn.query_row(
                    &query,
                    params_from_iter(path_chunk.iter().chain(term_chunk.iter())),
                    |row| row.get(0),
                )?;
                if matched {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    /// Find wiki documents whose indexed body may contain any of the given names.
    /// Returns `None` when a searchable name has no FTS tokens and needs a full scan.
    pub(crate) fn unlinked_mention_candidates(
        &self,
        terms: &[&str],
    ) -> Result<Option<HashSet<String>>, WikiError> {
        let mut phrases = Vec::new();
        for term in terms.iter().filter(|term| term.len() >= 3) {
            let folded = fold_text(term);
            let tokens: Vec<_> = folded
                .split(|character: char| !character.is_alphanumeric())
                .filter(|token| !token.is_empty())
                .collect();
            if tokens.is_empty() {
                return Ok(None);
            }
            let phrase = tokens.join(" ").replace('"', "\"\"");
            let expression = format!("body : \"{phrase}\"");
            if !phrases.contains(&expression) {
                phrases.push(expression);
            }
        }
        if phrases.is_empty() {
            return Ok(Some(HashSet::new()));
        }

        let query = phrases.join(" OR ");
        let conn = self.conn()?;
        const SQL: &str = "SELECT d.rel_path
             FROM documents_fts CROSS JOIN documents d ON d.id = documents_fts.rowid
             WHERE documents_fts MATCH ?1
               AND d.collection = 'wiki'
               AND d.rel_path NOT IN ('wiki/index.md', 'wiki/log.md')";
        let mut statement = conn.prepare_cached(SQL)?;
        let rows = statement.query_map([query.as_str()], |row| row.get(0))?;
        let paths: HashSet<String> = rows.collect::<Result<_, _>>()?;
        Ok(Some(paths))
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

fn first_prose_snippet(body: &str) -> Option<String> {
    body.lines()
        .map(str::trim)
        .find(|line| {
            !line.is_empty()
                && !line.starts_with('#')
                && !line.starts_with('>')
                && !line.starts_with("```")
                && !line.starts_with("---")
        })
        .map(|line| line.chars().take(120).collect())
}
