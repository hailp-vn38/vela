//! `wiki.graph()`: backlinks, outgoing links, orphans and graph data, computed
//! from the Markdown files of the vault.

mod data;
mod resolve;

#[cfg(test)]
mod tests;

pub(crate) use data::build_edges;
pub use data::{GraphData, GraphEdge, GraphNode};
pub(crate) use resolve::Resolver;

use crate::WikiError;
use crate::corpus::Corpus;
use crate::vault::Files;
#[cfg(test)]
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// The last graph built, with the index generation it was read at.
type CachedSnapshot = Option<(i64, Arc<GraphSnapshot>)>;

pub(crate) struct GraphCache {
    data: Mutex<CachedSnapshot>,
    #[cfg(test)]
    build_count: AtomicUsize,
}

struct GraphSnapshot {
    data: Arc<GraphData>,
    resolver: Resolver<'static>,
}

impl GraphCache {
    pub(crate) fn new() -> Self {
        Self {
            data: Mutex::new(None),
            #[cfg(test)]
            build_count: AtomicUsize::new(0),
        }
    }

    #[cfg(test)]
    fn record_build(&self) {
        self.build_count.fetch_add(1, Ordering::Relaxed);
    }

    #[cfg(test)]
    pub(crate) fn build_count(&self) -> usize {
        self.build_count.load(Ordering::Relaxed)
    }
}

#[derive(Clone, Copy)]
pub struct Graph<'a> {
    files: Files<'a>,
    cache: &'a GraphCache,
}

impl<'a> Graph<'a> {
    pub(crate) fn new(files: Files<'a>, cache: &'a GraphCache) -> Self {
        Self { files, cache }
    }

    fn snapshot(&self) -> Result<Arc<GraphSnapshot>, WikiError> {
        let index = self.files.index();
        index.sync()?;
        let generation = index.generation()?;
        if let Some((cached_generation, snapshot)) = self.lock_cache()?.as_ref()
            && *cached_generation == generation
        {
            return Ok(Arc::clone(snapshot));
        }

        // Built outside the cache lock so a cold build does not block other callers. The
        // corpus carries the generation it was read at, so a write during the build only
        // makes the next call rebuild.
        let corpus = Corpus::load_without_sync(&self.files)?;
        let resolver = Resolver::owned(&corpus.docs);
        let data = Arc::new(data::graph_data_with_resolver(&corpus.docs, &resolver)?);
        let snapshot = Arc::new(GraphSnapshot { data, resolver });
        #[cfg(test)]
        self.cache.record_build();
        *self.lock_cache()? = Some((corpus.generation, Arc::clone(&snapshot)));
        Ok(snapshot)
    }

    fn lock_cache(&self) -> Result<std::sync::MutexGuard<'_, CachedSnapshot>, WikiError> {
        self.cache
            .data
            .lock()
            .map_err(|_| WikiError::Index("graph cache poisoned".into()))
    }

    /// Links that point at `path` (a vault-relative path, with or without `.md`).
    pub fn backlinks(&self, path: &str) -> Result<Vec<GraphEdge>, WikiError> {
        let snapshot = self.snapshot()?;
        let data = &snapshot.data;
        let target = data::canonical_graph_path(data, path);
        Ok(data
            .edges
            .iter()
            .filter(|edge| edge.resolved_rel_path.as_deref() == Some(target.as_str()))
            .cloned()
            .collect())
    }

    /// Links written in `path`.
    pub fn outgoing(&self, path: &str) -> Result<Vec<GraphEdge>, WikiError> {
        let snapshot = self.snapshot()?;
        let data = &snapshot.data;
        let source = data::canonical_graph_path(data, path);
        Ok(data
            .edges
            .iter()
            .filter(|edge| edge.source_rel_path == source)
            .cloned()
            .collect())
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
        let snapshot = self.snapshot()?;
        let data = &snapshot.data;
        Ok(focus.map_or_else(
            || (**data).clone(),
            |focus| data::focused_graph_data(data, focus),
        ))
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
        let snapshot = self.snapshot()?;
        Ok(snapshot.resolver.resolve(spec, from).map(str::to_owned))
    }
}
