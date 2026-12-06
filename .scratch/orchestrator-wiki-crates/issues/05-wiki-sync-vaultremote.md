# 05: `wiki`: module `sync` và port `VaultRemote`

Status: ready-for-agent

**What to build:** Điều phối sync vault với git remote nằm trong `wiki` (fetch → phát hiện thay đổi → merge Markdown → commit → push, trạng thái, phân loại lỗi). Mọi lệnh `git` đi qua port `VaultRemote`. Crate không chạy process. Adapter process thật làm ở ticket 08.

Xem spec: [D3](../spec.md#d3-ngữ-nghĩa-vault-của-wiki-core-được-giữ). TK §3.3 (dòng Sync và `VaultRemote`), §5.1 (`sync`), §6 (`app/wiki_sync/git.rs`).

**Blocked by:** 02

## Nguồn

| Phần | Lấy từ |
|---|---|
| Điều phối, trạng thái | `crates/wiki-core/src/sync/mod.rs` (580 dòng, phải tách) |
| Merge Markdown | `crates/wiki-core/src/sync/merge.rs` |
| Kiểu `SyncConfig`, `SyncStatus`, `SyncReport`, `SyncError`, `SyncErrorKind`, `GitAuth`, `GitAuthor`, `DisabledReason`, `DeferReason` | `crates/wiki-core/src/sync/types.rs` |
| Phát hiện thay đổi | `crates/wiki-core/src/vault/changes.rs` (phần đã chuyển ở ticket 02 thì dùng lại) |
| Hàm thuần: `is_unsafe_remote`, `safe_remote`, `sanitize`, phân loại lỗi từ stderr | `crates/wiki-core/src/sync/git.rs` |
| Kịch bản test | `crates/wiki-core/src/sync/tests.rs` (17 test) |

## Chi tiết

- Port. Liệt kê mọi lệnh `git` mà `sync/mod.rs` đang gọi qua `self.git(..)`/`git_at(..)` (init, config, add, status porcelain, commit, fetch, merge, show file tại ref, rev-list ahead/behind, push, đọc branch, đọc/đặt remote, …). Mỗi thao tác khác nhau là một method có kiểu, không có method "chạy lệnh tùy ý":
  ```rust
  pub trait VaultRemote: Send + Sync {
      fn current_branch(&self, root: &Path) -> Result<Option<String>, RemoteError>;
      fn remote_url(&self, root: &Path) -> Result<Option<String>, RemoteError>;
      fn fetch(&self, root: &Path, branch: &str) -> Result<(), RemoteError>;
      fn commit(&self, root: &Path, message: &str, author: &GitAuthor) -> Result<bool, RemoteError>;
      fn push(&self, root: &Path, branch: &str) -> Result<(), RemoteError>;
      // … các thao tác còn lại sync_once cần
  }
  ```
  `RemoteError` mang `SyncErrorKind` (Auth, Network, Timeout, GitMissing, Git, …) do adapter phân loại. Danh sách method cuối cùng ghi vào Comments.
- `Wiki::builder(..).remote(Arc<dyn VaultRemote>)`. Không gọi `.remote` → `wiki.sync()` trả trạng thái `Disabled(DisabledReason::NotConfigured)` và `run()` trả lỗi tương ứng.
- `wiki.sync()`: `configure(SyncConfig)`, `run() -> Result<SyncReport, SyncError>` (như `VaultSync::sync_now`), `status()`, `refresh_status()`, `subscribe() -> broadcast::Receiver<SyncStatus>`. Giữ nguyên nghĩa: reader không được sync; remote không an toàn bị từ chối trước khi gọi port; file Markdown quá `max_file_mb` bị từ chối trước khi commit; bỏ qua `.wiki/` và file khóa; xung đột trang tạo bản copy xung đột; `log.md` được hợp; index được build lại sau khi merge trang từ remote.
- `SyncConfig` không chứa đường dẫn tới binary `git` hay biến môi trường SSH: đó là việc của adapter. Deploy key, known_hosts nằm ở config của adapter (ticket 08).
- `command_timeout()` cũ là chính sách của adapter, bỏ khỏi `wiki`.
- `test-support`:
  - `ScriptedRemote`: ghi lại thứ tự lời gọi và trả kết quả đã đặt trước (kể cả lỗi theo `SyncErrorKind`). Dùng cho test thứ tự thao tác, chuyển trạng thái, phân loại lỗi.
- Kịch bản cần git thật (17 test của wiki-core) chuyển sang `crates/wiki/tests/sync_git.rs`. File này có adapter test tối giản `crates/wiki/tests/support/git_remote.rs` gọi `std::process::Command("git")`. Được phép vì đó là crate test, không phải `src/`. Không có `git` trên máy thì test tự bỏ qua như `skip_without_git()` hiện nay. Không cài timeout hay kill process tree trong adapter test.

## Acceptance

- [ ] 17 kịch bản của `crates/wiki-core/src/sync/tests.rs` có mặt trong `crates/wiki/tests/sync_git.rs` (cùng tên hàm) và xanh. Riêng `no_git_disables_sync_and_ssh_arguments_are_headless` và phần kiểm tra tham số SSH thuộc adapter: chuyển sang ticket 08, ghi vào Comments.
- [ ] Test merge của `merge.rs` chạy không cần git.
- [ ] `sync_without_remote_is_disabled`: builder không có `.remote` → `status()` là `Disabled`.
- [ ] `unsafe_remote_rejected_before_port_call`: `ScriptedRemote` ghi 0 lời gọi `fetch`/`push`.
- [ ] `auth_error_keeps_retryable_status`: `ScriptedRemote` trả `Auth` ở `fetch` → trạng thái giữ nguyên nghĩa như `initial_auth_failure_keeps_a_retryable_status_bearing_sync`.
- [ ] `grep -rn "Command" crates/wiki/src` không có kết quả; `scripts/check-crate-seams.sh` xanh.
- [ ] `scripts/agent-test.sh package wiki` xanh.

## Comments
