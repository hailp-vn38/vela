use crate::graph::{Graph, GraphCache};
use crate::index::Index;
use crate::maintain::Maintain;
use crate::search::Search;
use crate::sync::SyncState;
use crate::tools::WikiTools;
use crate::vault::{Files, Origin, Scope, Vault, VaultEvent};
use crate::{EmbeddingProvider, LocalNgramEmbedder, VaultRemote, WikiConfig, WikiError, WikiSync};
use std::sync::Arc;
use tokio::sync::broadcast;

/// An open wiki vault. The first process to open a root is the writer; the
/// others are readers and never write into the vault.
#[derive(Clone)]
pub struct Wiki {
    vault: Arc<Vault>,
    sync: Arc<SyncState>,
    index: Arc<Index>,
    graph_cache: Arc<GraphCache>,
}

pub struct WikiBuilder {
    config: WikiConfig,
    remote: Option<Arc<dyn VaultRemote>>,
    embedder: Option<Arc<dyn EmbeddingProvider>>,
}

impl Wiki {
    pub fn builder(config: WikiConfig) -> WikiBuilder {
        WikiBuilder {
            config,
            remote: None,
            embedder: None,
        }
    }

    /// Synchronization with the vault's git remote.
    pub fn sync(&self) -> WikiSync<'_> {
        WikiSync {
            vault: &self.vault,
            state: &self.sync,
            maintain: self.maintain(),
        }
    }

    /// File operations; changes are attributed to `Origin::Server`.
    pub fn files(&self) -> Files<'_> {
        Files::new(&self.vault, &self.index, Origin::Server)
    }

    /// Vault-relative Markdown paths in a scope, ordered by their stored path.
    pub fn list_paths(&self, scope: Scope, limit: usize) -> Result<Vec<String>, WikiError> {
        self.index.list_paths(scope, limit)
    }

    /// Lexical, vector and hybrid search over the vault index.
    pub fn search(&self) -> Search<'_> {
        Search::new(&self.index)
    }

    /// Backlinks, outgoing links, orphans and graph data.
    pub fn graph(&self) -> Graph<'_> {
        Graph::new(self.files(), &self.graph_cache)
    }

    /// Refresh, lint, ingest state, `index.md`, `log.md` and `SCHEMA.md`.
    pub fn maintain(&self) -> Maintain<'_> {
        Maintain::new(
            self.files(),
            &self.index,
            self.vault.root(),
            self.vault.is_writable(),
        )
    }

    /// Embed chunks that have no vector yet; production goes through `maintain().refresh()`.
    #[cfg(test)]
    pub(crate) fn embed_pending(&self) -> Result<usize, WikiError> {
        self.index.embed_pending()
    }

    #[cfg(test)]
    pub(crate) fn index_total_changes(&self) -> u64 {
        self.index.total_changes()
    }

    #[cfg(test)]
    pub(crate) fn graph_build_count(&self) -> usize {
        self.graph_cache.build_count()
    }

    /// The wiki's tool catalog; cheap to clone and `'static`.
    pub fn tools(&self) -> WikiTools {
        WikiTools::new(self.clone())
    }

    pub fn subscribe(&self) -> broadcast::Receiver<VaultEvent> {
        self.vault.subscribe()
    }

    /// Report vault-relative paths changed by another process or tool.
    /// Returns `false` when every path is a write this process made itself.
    pub fn notice_external<I>(&self, paths: I) -> Result<bool, WikiError>
    where
        I: IntoIterator,
        I::Item: AsRef<str>,
    {
        self.vault.notice_external(paths)
    }

    pub fn is_writable(&self) -> bool {
        self.vault.is_writable()
    }

    /// Try to become the writer; `Ok(false)` while another process holds the lock.
    pub fn try_acquire_write(&self) -> Result<bool, WikiError> {
        self.vault.try_acquire_write()
    }
}

impl WikiBuilder {
    /// The port through which sync reaches git; without it sync is disabled.
    pub fn remote(mut self, remote: Arc<dyn VaultRemote>) -> Self {
        self.remote = Some(remote);
        self
    }

    /// Use `embedder` for vectors; defaults to `LocalNgramEmbedder`.
    pub fn embedder(mut self, embedder: Arc<dyn EmbeddingProvider>) -> Self {
        self.embedder = Some(embedder);
        self
    }

    pub fn open(self) -> Result<Wiki, WikiError> {
        let vault = Vault::open(&self.config.root)?;
        let sync = SyncState::new(self.remote, vault.subscribe());
        let embedder = self
            .embedder
            .unwrap_or_else(|| Arc::new(LocalNgramEmbedder::default()));
        let index = Arc::new(Index::open(vault.root(), vault.is_writable(), embedder)?);
        let hooked = Arc::clone(&index);
        vault.set_change_hook(move |paths| {
            if let Err(error) = hooked.reindex_paths(paths) {
                tracing::warn!(%error, "failed to update the wiki index");
            }
        });
        Ok(Wiki {
            vault: Arc::new(vault),
            sync: Arc::new(sync),
            index,
            graph_cache: Arc::new(GraphCache::new()),
        })
    }
}
