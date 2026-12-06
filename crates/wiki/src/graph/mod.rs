//! `wiki.graph()`: backlinks, outgoing links, orphans and graph data, computed
//! from the Markdown files of the vault.

mod data;
mod resolve;

#[cfg(test)]
mod tests;

pub use data::{GraphData, GraphEdge, GraphNode};
pub(crate) use data::{build_edges, canonical_path};
pub(crate) use resolve::Resolver;

use crate::WikiError;
use crate::corpus::Corpus;
use crate::vault::Files;
use std::path::Path;

#[derive(Clone, Copy)]
pub struct Graph<'a> {
    files: Files<'a>,
    root: &'a Path,
}

impl<'a> Graph<'a> {
    pub(crate) fn new(files: Files<'a>, root: &'a Path) -> Self {
        Self { files, root }
    }

    fn corpus(&self) -> Result<Corpus, WikiError> {
        Corpus::load(&self.files, self.root)
    }

    /// Links that point at `path` (a vault-relative path, with or without `.md`).
    pub fn backlinks(&self, path: &str) -> Result<Vec<GraphEdge>, WikiError> {
        let corpus = self.corpus()?;
        let target = canonical_path(&corpus.docs, path);
        let mut edges = build_edges(&corpus.docs);
        edges.retain(|edge| edge.resolved_rel_path.as_deref() == Some(target.as_str()));
        Ok(edges)
    }

    /// Links written in `path`.
    pub fn outgoing(&self, path: &str) -> Result<Vec<GraphEdge>, WikiError> {
        let corpus = self.corpus()?;
        let source = canonical_path(&corpus.docs, path);
        let mut edges = build_edges(&corpus.docs);
        edges.retain(|edge| edge.source_rel_path == source);
        Ok(edges)
    }

    /// Wiki pages (system pages excepted) no other non-system page links to.
    pub fn orphans(&self) -> Result<Vec<String>, WikiError> {
        let data = self.data(None)?;
        Ok(data
            .nodes
            .into_iter()
            .filter(|node| node.is_orphan && node.collection == crate::Scope::Wiki)
            .map(|node| node.rel_path)
            .collect())
    }

    /// Nodes, edges and unresolved targets. With `focus`, only that page and
    /// the pages it links to or that link to it.
    pub fn data(&self, focus: Option<&str>) -> Result<GraphData, WikiError> {
        let corpus = self.corpus()?;
        data::graph_data(&corpus.docs, focus)
    }

    /// Resolve `[[target]]` (brackets optional) as written in `from`; returns the vault-relative path.
    pub fn resolve_wikilink(
        &self,
        target: &str,
        from: Option<&str>,
    ) -> Result<Option<String>, WikiError> {
        let trimmed = target.trim();
        let inner = trimmed
            .strip_prefix("[[")
            .and_then(|rest| rest.strip_suffix("]]"))
            .unwrap_or(trimmed);
        let before_alias = inner.split('|').next().unwrap_or(inner);
        let spec = before_alias.split('#').next().unwrap_or(before_alias);
        let corpus = self.corpus()?;
        Ok(Resolver::new(&corpus.docs)
            .resolve(spec, from)
            .map(|doc| doc.path.clone()))
    }
}
