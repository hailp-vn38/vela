//! SSE feed that tells Admin clients when the Knowledge vault changed.
//!
//! One shared poller compares file metadata under `wiki/` and `sources/` and the index database.
//! It only `stat`s files, so it never takes the engine's database lock or runs lint, and it sends
//! events only when something changed. Events are hints: clients still read state over REST.

use std::collections::BTreeMap;
use std::convert::Infallible;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use axum::extract::{Request, State};
use axum::http::{HeaderValue, header};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use tokio::sync::{broadcast, watch};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use super::{knowledge_unavailable, open_wiki};
use crate::app::AppState;

/// How often the shared poller compares the vault metadata.
const CHECK_INTERVAL: Duration = Duration::from_secs(1);
/// A write touches several files, so wait for it to settle before telling clients.
const SETTLE_DELAY: Duration = Duration::from_millis(300);
/// Above this many changed paths the event carries `truncated: true` and clients reload everything.
const MAX_PATHS: usize = 200;
/// Key prefix for index database files, which are never reported as changed paths.
const INDEX_KEY: &str = "#index/";
const BROADCAST_CAPACITY: usize = 64;

/// Metadata of every watched file, keyed by its Admin path (`wiki/...` or `raw/...`).
type Snapshot = BTreeMap<String, (Option<SystemTime>, u64)>;

struct WatchedRoots {
    /// Vault folders and the Admin path prefix their files use.
    folders: Vec<(PathBuf, &'static str)>,
    /// SQLite files whose changes mean the index (graph, counts, embeddings) moved.
    index_files: Vec<PathBuf>,
}

struct WatcherTask {
    cancel: CancellationToken,
    ready: watch::Receiver<bool>,
    _join: JoinHandle<()>,
}

#[derive(Default)]
struct HubState {
    subscribers: usize,
    generation: u64,
    watcher: Option<WatcherTask>,
}

/// Process-wide broadcaster and lazy lifecycle for the Knowledge filesystem poller.
pub(in crate::app) struct KnowledgeEventHub {
    events: broadcast::Sender<serde_json::Value>,
    state: std::sync::Mutex<HubState>,
    #[cfg(test)]
    watcher_starts: std::sync::atomic::AtomicUsize,
}

impl KnowledgeEventHub {
    pub(in crate::app) fn new() -> Self {
        let (events, _) = broadcast::channel(BROADCAST_CAPACITY);
        Self {
            events,
            state: std::sync::Mutex::new(HubState::default()),
            #[cfg(test)]
            watcher_starts: std::sync::atomic::AtomicUsize::new(0),
        }
    }

    fn publish(&self, generation: u64, data: serde_json::Value) {
        let state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if state.subscribers > 0 && state.generation == generation {
            let _ = self.events.send(data);
        }
    }

    fn subscribe(
        self: &Arc<Self>,
        roots: Arc<WatchedRoots>,
        stopping: CancellationToken,
    ) -> KnowledgeEventSubscription {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let events = self.events.subscribe();
        state.subscribers += 1;

        if state.watcher.is_none() {
            state.generation = state.generation.wrapping_add(1);
            let generation = state.generation;
            let (ready_tx, ready) = watch::channel(false);
            let cancel = CancellationToken::new();
            let task_cancel = cancel.clone();
            let task_stopping = stopping.clone();
            let hub = Arc::downgrade(self);
            let task_roots = Arc::clone(&roots);
            let join = tokio::spawn(async move {
                let initial = tokio::select! {
                    biased;
                    _ = task_stopping.cancelled() => return,
                    _ = task_cancel.cancelled() => return,
                    snapshot = take_snapshot(&task_roots) => snapshot,
                };
                let mut previous = initial.unwrap_or_default();
                ready_tx.send_replace(true);
                loop {
                    tokio::select! {
                        biased;
                        _ = task_stopping.cancelled() => return,
                        _ = task_cancel.cancelled() => return,
                        _ = tokio::time::sleep(CHECK_INTERVAL) => {}
                    }
                    let current = tokio::select! {
                        biased;
                        _ = task_stopping.cancelled() => return,
                        _ = task_cancel.cancelled() => return,
                        snapshot = take_snapshot(&task_roots) => snapshot,
                    };
                    let Some(current) = current else {
                        continue;
                    };
                    if current == previous {
                        continue;
                    }
                    tokio::select! {
                        biased;
                        _ = task_stopping.cancelled() => return,
                        _ = task_cancel.cancelled() => return,
                        _ = tokio::time::sleep(SETTLE_DELAY) => {}
                    }
                    let settled = tokio::select! {
                        biased;
                        _ = task_stopping.cancelled() => return,
                        _ = task_cancel.cancelled() => return,
                        snapshot = take_snapshot(&task_roots) => snapshot.unwrap_or(current),
                    };
                    if settled == previous {
                        continue;
                    }
                    let (paths, truncated) = changed_paths(&previous, &settled);
                    previous = settled;
                    let data = serde_json::json!({ "paths": paths, "truncated": truncated });
                    if let Some(hub) = hub.upgrade() {
                        hub.publish(generation, data);
                    } else {
                        return;
                    }
                }
            });
            state.watcher = Some(WatcherTask {
                cancel,
                ready: ready.clone(),
                _join: join,
            });
            #[cfg(test)]
            self.watcher_starts
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }

        let ready = state
            .watcher
            .as_ref()
            .expect("watcher is started before a subscription is returned")
            .ready
            .clone();
        KnowledgeEventSubscription {
            events,
            ready,
            _guard: KnowledgeEventSubscriptionGuard {
                hub: Arc::clone(self),
            },
        }
    }
}

impl Default for KnowledgeEventHub {
    fn default() -> Self {
        Self::new()
    }
}

struct KnowledgeEventSubscription {
    events: broadcast::Receiver<serde_json::Value>,
    ready: watch::Receiver<bool>,
    _guard: KnowledgeEventSubscriptionGuard,
}

impl KnowledgeEventSubscription {
    async fn wait_ready(&mut self, stopping: &CancellationToken) -> bool {
        loop {
            if *self.ready.borrow() {
                return true;
            }
            tokio::select! {
                biased;
                _ = stopping.cancelled() => return false,
                changed = self.ready.changed() => {
                    if changed.is_err() {
                        return false;
                    }
                }
            }
        }
    }
}

struct KnowledgeEventSubscriptionGuard {
    hub: Arc<KnowledgeEventHub>,
}

impl Drop for KnowledgeEventSubscriptionGuard {
    fn drop(&mut self) {
        let mut state = self
            .hub
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        state.subscribers = state.subscribers.saturating_sub(1);
        if state.subscribers == 0
            && let Some(watcher) = state.watcher.take()
        {
            watcher.cancel.cancel();
        }
    }
}

fn snapshot(roots: &WatchedRoots) -> Snapshot {
    let mut out = Snapshot::new();
    for (root, prefix) in &roots.folders {
        let mut stack = vec![root.clone()];
        while let Some(dir) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                if entry.file_name().to_string_lossy().starts_with('.') {
                    continue;
                }
                let Ok(file_type) = entry.file_type() else {
                    continue;
                };
                let path = entry.path();
                if file_type.is_dir() {
                    stack.push(path);
                } else if file_type.is_file()
                    && let Ok(meta) = entry.metadata()
                {
                    out.insert(
                        admin_path(root, &path, prefix),
                        (meta.modified().ok(), meta.len()),
                    );
                }
            }
        }
    }
    for file in &roots.index_files {
        if let Ok(meta) = std::fs::metadata(file) {
            let name = file.file_name().unwrap_or_default().to_string_lossy();
            out.insert(
                format!("{INDEX_KEY}{name}"),
                (meta.modified().ok(), meta.len()),
            );
        }
    }
    out
}

fn admin_path(root: &Path, path: &Path, prefix: &str) -> String {
    let rel = path.strip_prefix(root).unwrap_or(path);
    let parts: Vec<_> = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect();
    format!("{prefix}/{}", parts.join("/"))
}

/// File paths that were added, removed or modified between two snapshots.
fn changed_paths(before: &Snapshot, after: &Snapshot) -> (Vec<String>, bool) {
    let mut paths: Vec<String> = before
        .iter()
        .filter(|(key, value)| after.get(*key) != Some(value))
        .map(|(key, _)| key)
        .chain(after.keys().filter(|key| !before.contains_key(*key)))
        .filter(|key| !key.starts_with(INDEX_KEY))
        .cloned()
        .collect();
    paths.sort();
    let truncated = paths.len() > MAX_PATHS;
    paths.truncate(MAX_PATHS);
    (paths, truncated)
}

async fn take_snapshot(roots: &Arc<WatchedRoots>) -> Option<Snapshot> {
    let roots = roots.clone();
    tokio::task::spawn_blocking(move || snapshot(&roots))
        .await
        .ok()
}

fn knowledge_event_data(
    event: Result<serde_json::Value, broadcast::error::RecvError>,
) -> Option<serde_json::Value> {
    match event {
        Ok(data) => Some(data),
        Err(broadcast::error::RecvError::Lagged(_)) => {
            Some(serde_json::json!({ "paths": [], "truncated": true }))
        }
        Err(broadcast::error::RecvError::Closed) => None,
    }
}

/// `GET /api/admin/knowledge/events`: `ready` once, then `knowledge_changed` per vault change.
pub(in crate::app::admin) async fn knowledge_events(
    State(state): State<AppState>,
    req: Request,
) -> Response {
    if open_wiki(&state).await.is_none() {
        return knowledge_unavailable(&req);
    }
    let vault_dir = state.config.wiki.vault_dir.clone();
    let db = vault_dir.join(".wiki").join("wiki.sqlite");
    let mut wal = db.clone().into_os_string();
    wal.push("-wal");
    let roots = Arc::new(WatchedRoots {
        folders: vec![
            (vault_dir.join("wiki"), "wiki"),
            (vault_dir.join("sources"), "raw"),
        ],
        index_files: vec![db, PathBuf::from(wal)],
    });
    let stopping = state.lifecycle.stopping().clone();
    let sync_events = state
        .wiki_sync_service
        .get()
        .map(|service| service.subscribe());
    let subscription = state.knowledge_event_hub.subscribe(roots, stopping.clone());
    let messages = futures_util::stream::unfold(
        (true, subscription, stopping, sync_events),
        |(send_ready, mut subscription, stopping, mut sync_events)| async move {
            if send_ready {
                if !subscription.wait_ready(&stopping).await {
                    return None;
                }
                return Some((
                    Ok::<Event, Infallible>(Event::default().event("ready").data("{}")),
                    (false, subscription, stopping, sync_events),
                ));
            };
            loop {
                tokio::select! {
                    biased;
                    _ = stopping.cancelled() => return None,
                    event = async { match sync_events.as_mut() { Some(events) => events.recv().await, None => std::future::pending::<Result<_, _>>().await } } => {
                        let status = match event {
                            Ok(status) => status,
                            Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                                // A fresh GET gives the current state after a lagged subscriber reconnects.
                                continue;
                            }
                            Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                                sync_events = None;
                                continue;
                            }
                        };
                        let data = serde_json::to_string(&status).unwrap_or_else(|_| "{}".into());
                        return Some((Ok(Event::default().event("sync_status").data(data)), (false, subscription, stopping, sync_events)));
                    }
                    event = subscription.events.recv() => {
                        let Some(data) = knowledge_event_data(event) else {
                            return None;
                        };
                        return Some((
                            Ok(Event::default()
                                .event("knowledge_changed")
                                .data(data.to_string())),
                            (false, subscription, stopping, sync_events),
                        ));
                    }
                }
            }
        },
    );

    let mut response = Sse::new(messages)
        .keep_alive(
            KeepAlive::new()
                .interval(Duration::from_secs(15))
                .text("keepalive"),
        )
        .into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;

    fn entry(len: u64) -> (Option<SystemTime>, u64) {
        (Some(SystemTime::UNIX_EPOCH), len)
    }

    #[test]
    fn changed_paths_reports_added_removed_and_modified_files_but_not_index_files() {
        let before = Snapshot::from([
            ("wiki/kept.md".into(), entry(1)),
            ("wiki/edited.md".into(), entry(1)),
            ("raw/removed.md".into(), entry(1)),
            (format!("{INDEX_KEY}wiki.db"), entry(1)),
        ]);
        let after = Snapshot::from([
            ("wiki/kept.md".into(), entry(1)),
            ("wiki/edited.md".into(), entry(2)),
            ("raw/added.md".into(), entry(1)),
            (format!("{INDEX_KEY}wiki.db"), entry(2)),
        ]);
        let (paths, truncated) = changed_paths(&before, &after);
        assert_eq!(paths, ["raw/added.md", "raw/removed.md", "wiki/edited.md"]);
        assert!(!truncated);
    }

    #[tokio::test]
    async fn connections_share_one_poller_and_restart_after_the_last_disconnects() {
        let temp = tempfile::tempdir().unwrap();
        let wiki_root = temp.path().join("wiki");
        std::fs::create_dir_all(&wiki_root).unwrap();
        let roots = Arc::new(WatchedRoots {
            folders: vec![(wiki_root, "wiki")],
            index_files: Vec::new(),
        });
        let hub = Arc::new(KnowledgeEventHub::new());
        let stopping = CancellationToken::new();

        let mut first = hub.subscribe(Arc::clone(&roots), stopping.clone());
        assert!(first.wait_ready(&stopping).await);
        let mut second = hub.subscribe(Arc::clone(&roots), stopping.clone());
        assert!(second.wait_ready(&stopping).await);
        assert_eq!(hub.watcher_starts.load(Ordering::Relaxed), 1);

        drop(first);
        assert_eq!(
            hub.state.lock().unwrap().subscribers,
            1,
            "one remaining connection keeps the poller alive"
        );
        drop(second);
        assert!(hub.state.lock().unwrap().watcher.is_none());

        let mut third = hub.subscribe(roots, stopping.clone());
        assert!(third.wait_ready(&stopping).await);
        assert_eq!(hub.watcher_starts.load(Ordering::Relaxed), 2);
        stopping.cancel();
        drop(third);
    }

    #[tokio::test]
    async fn lagged_connection_receives_a_full_reload_hint() {
        let temp = tempfile::tempdir().unwrap();
        let roots = Arc::new(WatchedRoots {
            folders: vec![(temp.path().to_path_buf(), "wiki")],
            index_files: Vec::new(),
        });
        let hub = Arc::new(KnowledgeEventHub::new());
        let stopping = CancellationToken::new();
        let mut subscription = hub.subscribe(roots, stopping.clone());
        assert!(subscription.wait_ready(&stopping).await);

        for _ in 0..=BROADCAST_CAPACITY {
            hub.events
                .send(serde_json::json!({ "paths": ["wiki/old.md"] }))
                .unwrap();
        }
        let data = knowledge_event_data(subscription.events.recv().await).unwrap();
        assert_eq!(data, serde_json::json!({ "paths": [], "truncated": true }));

        stopping.cancel();
    }
}
