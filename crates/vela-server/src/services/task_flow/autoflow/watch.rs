//! Phát hiện file Markdown chép thẳng vào `sources/` để Auto-Flow ingest.
//!
//! Đọc và hash mọi file của vault, giải lại toàn bộ link và giữ khóa
//! database suốt thời gian chạy. Vòng này chỉ `stat` các file `.md` trong `sources/` và báo
//! khi danh sách đường dẫn, mtime hoặc kích thước thay đổi.
//!
//! Chỉ quét `sources/` (spec D13): mọi ghi vault khác đã đi qua `wiki::Wiki`. File chép tay vào
//! `sources/` được báo cho `wiki` (`notice_external`) để index theo kịp.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use tokio_util::sync::CancellationToken;
use wiki::Wiki;

use super::{SOURCES_POLL_INTERVAL, Shared};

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

/// Chụp metadata `sources/`; khóa là đường dẫn tương đối từ gốc vault (`sources/a.md`).
pub(crate) fn snapshot_vault(vault_root: &Path) -> SourcesSnapshot {
    snapshot_sources(&vault_root.join("sources"))
        .into_iter()
        .map(|(rel, meta)| (Path::new("sources").join(rel), meta))
        .collect()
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

/// Một lượt quét: so snapshot rồi báo `wiki` các đường dẫn đổi để index của nó theo kịp. Trả
/// snapshot mới và `true` khi `sources/` có file mới, sửa hoặc xóa.
pub(crate) fn scan_once(
    vault_root: &Path,
    wiki: Option<&Wiki>,
    previous: SourcesSnapshot,
) -> (SourcesSnapshot, bool) {
    let current = snapshot_vault(vault_root);
    if current == previous {
        return (current, false);
    }
    if let Some(wiki) = wiki
        && let Err(err) = wiki.notice_external(diff_snapshots(&previous, &current))
    {
        tracing::warn!(error = %err, "wiki external change notice failed");
    }
    (current, true)
}

/// Chạy nền: so snapshot mỗi chu kỳ; khi `sources/` đổi thì ghi thời điểm đổi (cho bước chờ chép
/// xong) rồi báo vòng auto-flow.
pub(super) fn spawn(
    vault_root: PathBuf,
    wiki: Wiki,
    shared: Arc<Shared>,
    cancel: CancellationToken,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut previous = {
            let root = vault_root.clone();
            tokio::task::spawn_blocking(move || snapshot_vault(&root))
                .await
                .unwrap_or_default()
        };
        let mut ticker = tokio::time::interval(SOURCES_POLL_INTERVAL);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        ticker.tick().await;
        loop {
            tokio::select! {
                () = cancel.cancelled() => return,
                _ = ticker.tick() => {}
            }
            let root = vault_root.clone();
            let wiki = wiki.clone();
            let prev = std::mem::take(&mut previous);
            match tokio::task::spawn_blocking(move || scan_once(&root, Some(&wiki), prev)).await {
                Ok((snapshot, changed)) => {
                    previous = snapshot;
                    if changed {
                        shared.sources_changed();
                    }
                }
                Err(err) => tracing::warn!(error = %err, "wiki sources disk sync task panicked"),
            }
        }
    })
}

#[cfg(test)]
#[path = "watch_tests.rs"]
mod tests;
