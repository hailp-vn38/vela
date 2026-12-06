//! Phát hiện file Markdown chép thẳng vào `sources/` để Auto-Flow ingest.
//!
//! `WikiEngine::sync_index()` đọc và hash mọi file của vault, giải lại toàn bộ link và giữ khóa
//! database suốt thời gian chạy. Vòng này chỉ `stat` các file `.md` trong `sources/` và gọi
//! `sync_index()` khi danh sách đường dẫn, mtime hoặc kích thước thay đổi.
//!
//! Phần quét `wiki/` bỏ ở ticket 25: agent của flow ghi vault qua `llm_wiki::WikiEngine`, nên
//! `wiki::Wiki` phải được báo các đường dẫn đổi (`notice_external`) để index của nó theo kịp.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, SystemTime};

use llm_wiki::WikiEngine;
use tokio::sync::Notify;
use wiki::Wiki;

/// Chu kỳ kiểm tra metadata của `sources/`.
const SOURCES_POLL_INTERVAL: Duration = Duration::from_secs(30);

/// Metadata của từng file `.md` dưới `sources/`, khóa theo đường dẫn tương đối.
pub(crate) type SourcesSnapshot = BTreeMap<PathBuf, (Option<SystemTime>, u64)>;

/// Chụp metadata các file `.md` (bỏ qua file và thư mục ẩn) mà không đọc nội dung.
pub(crate) fn snapshot_sources(root: &Path) -> SourcesSnapshot {
    let mut out = SourcesSnapshot::new();
    let mut stack = vec![root.to_path_buf()];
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
                continue;
            }
            let is_md = path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("md"));
            if !file_type.is_file() || !is_md {
                continue;
            }
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            let rel = path.strip_prefix(root).unwrap_or(&path).to_path_buf();
            out.insert(rel, (meta.modified().ok(), meta.len()));
        }
    }
    out
}

/// Chụp metadata cả `sources/` lẫn `wiki/`; khóa là đường dẫn tương đối từ gốc vault
/// (`sources/a.md`, `wiki/b.md`).
pub(crate) fn snapshot_vault(vault_root: &Path) -> SourcesSnapshot {
    let mut out = SourcesSnapshot::new();
    for folder in ["sources", "wiki"] {
        for (rel, meta) in snapshot_sources(&vault_root.join(folder)) {
            out.insert(Path::new(folder).join(rel), meta);
        }
    }
    out
}

/// Đường dẫn (tương đối từ gốc vault, dấu `/`) được thêm, sửa hoặc xóa giữa hai snapshot.
pub(crate) fn diff_snapshots(previous: &SourcesSnapshot, current: &SourcesSnapshot) -> Vec<String> {
    let as_vault_path = |path: &PathBuf| {
        path.components()
            .map(|part| part.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/")
    };
    let mut changed: Vec<String> = current
        .iter()
        .filter(|(path, meta)| previous.get(*path) != Some(*meta))
        .map(|(path, _)| as_vault_path(path))
        .collect();
    changed.extend(
        previous
            .keys()
            .filter(|path| !current.contains_key(*path))
            .map(as_vault_path),
    );
    changed.sort();
    changed
}

/// Một lượt quét: so snapshot, báo `wiki` các đường dẫn đổi, rồi sync index của engine cũ.
/// Trả snapshot mới và `Ok(true)` khi index của engine cũ có nguồn mới, sửa hoặc xóa. Sync lỗi
/// thì trả snapshot cũ để thử lại.
pub(crate) fn scan_once(
    vault_root: &Path,
    engine: &WikiEngine,
    wiki: Option<&Wiki>,
    previous: SourcesSnapshot,
) -> (SourcesSnapshot, Result<bool, llm_wiki::WikiError>) {
    let current = snapshot_vault(vault_root);
    if current == previous {
        return (current, Ok(false));
    }
    if let Some(wiki) = wiki
        && let Err(err) = wiki.notice_external(diff_snapshots(&previous, &current))
    {
        tracing::warn!(error = %err, "wiki external change notice failed");
    }
    match engine.sync_index() {
        Ok(stats) => (
            current,
            Ok(stats.indexed_new + stats.updated + stats.removed > 0),
        ),
        Err(err) => (previous, Err(err)),
    }
}

/// Chạy nền: so snapshot mỗi chu kỳ, chỉ sync index khi vault đổi và báo Auto-Flow khi index
/// thật sự có nguồn mới, sửa hoặc xóa. `wiki` được mở lười (xem `AppState::get_or_init_wiki`),
/// nên mỗi chu kỳ đọc lại ô chia sẻ.
pub(crate) fn spawn_sources_disk_sync(
    engine: Arc<WikiEngine>,
    wiki: Arc<OnceLock<Wiki>>,
    autoflow_notify: Arc<Notify>,
) {
    let root = engine.config().data_root.clone();
    tokio::spawn(async move {
        // Lúc khởi động index đã được sync, nên snapshot đầu tiên là mốc so sánh.
        let mut previous = {
            let root = root.clone();
            tokio::task::spawn_blocking(move || snapshot_vault(&root))
                .await
                .unwrap_or_default()
        };
        let mut ticker = tokio::time::interval(SOURCES_POLL_INTERVAL);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        ticker.tick().await;
        loop {
            ticker.tick().await;
            let root = root.clone();
            let engine = engine.clone();
            let wiki = wiki.get().cloned();
            let prev = std::mem::take(&mut previous);
            let outcome =
                tokio::task::spawn_blocking(move || scan_once(&root, &engine, wiki.as_ref(), prev))
                    .await;
            match outcome {
                Ok((snapshot, result)) => {
                    previous = snapshot;
                    match result {
                        Ok(true) => autoflow_notify.notify_one(),
                        Ok(false) => {}
                        Err(err) => tracing::warn!(error = %err, "wiki sources disk sync failed"),
                    }
                }
                Err(err) => tracing::warn!(error = %err, "wiki sources disk sync task panicked"),
            }
        }
    });
}

#[cfg(test)]
#[path = "sources_watch_tests.rs"]
mod tests;
