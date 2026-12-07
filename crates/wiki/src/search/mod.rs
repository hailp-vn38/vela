//! `wiki.search().run(...)`: lexical, vector and hybrid search in one call.

mod lex;
mod rrf;
mod vector;

#[cfg(test)]
mod tests;

use crate::WikiError;
use crate::index::Index;
use crate::vault::Scope;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SearchMode {
    /// Lexical and vector results fused; lexical only until chunks are embedded.
    Hybrid,
    Lex,
    Vec,
}

#[derive(Debug, Clone)]
pub struct SearchQuery {
    pub text: String,
    pub limit: usize,
    /// Which part of the vault to search; defaults to the wiki.
    pub scope: Scope,
    /// Frontmatter `(key, value)` pairs that must all match (case-insensitive).
    pub metadata: Vec<(String, String)>,
}

impl SearchQuery {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            limit: 10,
            scope: Scope::Wiki,
            metadata: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Hit {
    /// Vault-relative path, e.g. `wiki/concepts/a.md`.
    pub path: String,
    pub title: String,
    pub score: f32,
    pub snippet: String,
}

pub struct Search<'a> {
    index: &'a Index,
}

impl<'a> Search<'a> {
    pub(crate) fn new(index: &'a Index) -> Self {
        Self { index }
    }

    pub fn run(&self, query: &SearchQuery, mode: SearchMode) -> Result<Vec<Hit>, WikiError> {
        match mode {
            SearchMode::Lex => lex::search(self.index, query, query.limit),
            SearchMode::Vec => vector::search(self.index, query, query.limit),
            SearchMode::Hybrid => {
                let pool = query.limit.saturating_mul(4).max(20);
                let lexical = lex::search(self.index, query, pool)?;
                if !self.index.embedder().is_semantic() {
                    return Ok(rrf::fuse(lexical, Vec::new(), query.limit));
                }
                let semantic = vector::search(self.index, query, pool).unwrap_or_else(|error| {
                    tracing::warn!(%error, "vector search failed; using lexical results only");
                    Vec::new()
                });
                Ok(rrf::fuse(lexical, semantic, query.limit))
            }
        }
    }
}

/// SQL fragment and parameters restricting a `documents d` query by scope and metadata.
pub(crate) fn filter_sql(query: &SearchQuery) -> (String, Vec<String>) {
    let mut sql = String::new();
    let mut params = Vec::new();
    match query.scope {
        Scope::Wiki => sql.push_str(" AND d.collection = 'wiki'"),
        Scope::Raw => sql.push_str(" AND d.collection = 'sources'"),
        Scope::All => {}
    }
    for (key, value) in &query.metadata {
        sql.push_str(
            " AND EXISTS (SELECT 1 FROM document_metadata m WHERE m.document_id = d.id \
             AND m.meta_key = ? AND m.val_str_ci = ?)",
        );
        params.push(key.clone());
        params.push(value.to_lowercase());
    }
    (sql, params)
}
