//! The Knowledge vault as the application holds it.
use crate::config::AppConfig;
use std::sync::Arc;

/// The Knowledge vault: one shared `Wiki`, its sync, its MCP and its Admin readers.
#[derive(Clone)]
pub(crate) struct KnowledgeState {
    /// The single `Wiki` (vault lock owner) shared by Knowledge MCP and Git sync.
    pub(crate) wiki: Arc<std::sync::OnceLock<wiki::Wiki>>,
    /// Serializes the first open of `wiki`: a second concurrent open would only get a reader.
    pub(super) wiki_open_lock: Arc<std::sync::Mutex<()>>,
    /// Git sync is initialized once per server lifetime and shared by HTTP/SSE callers.
    pub(crate) sync_service: Arc<std::sync::OnceLock<Arc<crate::app::wiki_sync::WikiSyncService>>>,
    /// Sync settings (TOML or saved from the admin web) and the git auth they choose.
    pub(crate) sync: Arc<crate::app::wiki_sync::WikiSyncControl>,
    /// One shared Knowledge file poller for all Admin SSE connections.
    pub(in crate::app) event_hub: Arc<crate::app::admin::knowledge::events::KnowledgeEventHub>,
    pub(crate) write_gate: Arc<crate::app::KnowledgeWriteGate>,
    pub(crate) mcp: Arc<std::sync::OnceLock<crate::tools::knowledge_mcp::KnowledgeMcpHandles>>,
    /// Bounds the Wiki Chat answers running at once.
    pub(crate) chat_admission: Arc<tokio::sync::Semaphore>,
}

impl KnowledgeState {
    /// Opens the shared `Wiki` once, from `[wiki] vault_dir`. Blocking.
    pub(super) fn open_wiki(&self, config: &AppConfig) -> Option<wiki::Wiki> {
        if let Some(wiki) = self.wiki.get() {
            return Some(wiki.clone());
        }
        let _opening = self
            .wiki_open_lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(wiki) = self.wiki.get() {
            return Some(wiki.clone());
        }
        let vault_dir = &config.wiki.vault_dir;
        let remote = self.sync.remote();
        let opened = std::fs::create_dir_all(vault_dir)
            .map_err(|error| wiki::WikiError::Io(error.to_string()))
            .and_then(|()| {
                wiki::Wiki::builder(wiki::WikiConfig::new(vault_dir))
                    .remote(Arc::new(remote))
                    .open()
            });
        match opened {
            Ok(opened) => Some(self.wiki.get_or_init(|| opened).clone()),
            Err(error) => {
                tracing::warn!(event = "wiki_open_failed", %error, "Shared wiki could not open");
                None
            }
        }
    }
}
