# 08: Server: `Wiki` dùng chung, knowledge MCP và wiki_sync chuyển sang crate `wiki`

Status: resolved

**What to build:** Server mở **một** `wiki::Wiki` (chủ khóa vault duy nhất của process) thay `wiki_core::Vault`. Knowledge MCP (HTTP trong server) và Git sync chuyển sang dùng nó trong cùng ticket, vì hai chỗ này đang chia nhau một chủ khóa. Cài port `VaultRemote` bằng process `git` ở server.

Xem spec: [D3](../spec.md#d3-ngữ-nghĩa-vault-của-wiki-core-được-giữ), [D4](../spec.md#d4-catalog-tool-nhận-ngân-sách-đọc). TK §3.3 (dòng `VaultRemote`), §6 (`tools/knowledge_mcp/`, `app/wiki_sync/`), §7 bước 2.

**Blocked by:** 05, 06

## Hiện trạng

- `app/state.rs`: `wiki_vault: Arc<OnceLock<Arc<wiki_core::Vault>>>`, mở trễ bằng `get_or_init_wiki_vault(engine)` từ `engine.config().data_root`. Gọi ở `app/mod.rs:105` và `app/wiki_sync/mod.rs:301`.
- `state.wiki_engine: Option<Arc<llm_wiki::WikiEngine>>` vẫn tồn tại cho Admin knowledge (ticket 09) và cho `orchestrator-flow` (tới ticket 25). **Không đụng** ở ticket này.
- `tools/knowledge_mcp/` (~2.3k dòng) dùng `wiki_mcp::{ToolHost, Policy, ..}` và `wiki_core::Vault`. `host.rs`, `staging.rs` còn gọi `llm_wiki` (`write_topic_source`, `execute_llm_tool_with_budget`).
- `app/wiki_sync/mod.rs` (338 dòng) dùng `wiki_core::{VaultSync, SyncConfig, GitAuth, GitAuthor, SyncErrorKind, SyncStatus}` và `orchestrator_flow_rs::{TaskFilter, TaskManager}` (kiểm tra Task ingest đang chạy, giữ nguyên tới ticket 25).
- `app/knowledge_write_gate/` chặn ghi trong lúc sync.

## Chi tiết

- `crates/vela-server/Cargo.toml`: thêm `wiki = { path = "../wiki" }`. Chưa xóa `wiki-core`, `wiki-mcp`, `llm-wiki-rs`.
- `app/state.rs`: thay `wiki_vault` bằng `wiki: Arc<OnceLock<Arc<wiki::Wiki>>>` và `get_or_init_wiki()`. Mở bằng `Wiki::builder(WikiConfig::new(vault_dir)).remote(git_remote).open()`. Lấy `vault_dir` từ config (`config.wiki.vault_dir`), không qua `engine.config().data_root`. Mở trong `spawn_blocking` nếu đang ở ngữ cảnh async.
- **Adapter git** `app/wiki_sync/git.rs` (mới, file riêng vì `mod.rs` đã ~340 dòng; tách tiếp `git/{mod.rs, process.rs, ssh.rs, tests.rs}` nếu quá 300 dòng):
  - `pub(crate) struct ProcessGitRemote { git_path, auth: GitAuth, command_timeout }` cài `wiki::VaultRemote`.
  - Lấy từ `crates/wiki-core/src/sync/git.rs`: `run_git` (timeout lệnh), `kill_process_tree`, `find_git`, `is_executable`, `ssh_command`, `ssh_environment`, `hostname`, phân loại stderr ra `SyncErrorKind`.
  - Chạy `git` không tương tác (`GIT_TERMINAL_PROMPT=0`, `BatchMode=yes` như bản cũ).
  - Không có `git` → `RemoteError` loại `GitMissing`; sync vào trạng thái `Disabled` như hiện nay.
- `app/wiki_sync/mod.rs`: thay `VaultSync::configure(vault, config)` bằng `wiki.sync().configure(config)` và `sync.sync_now()` bằng `wiki.sync().run()` (vẫn trong `spawn_blocking`). Giữ nguyên lịch, debounce, write gate, `forward_status_events`, và `ingest_job_running` (vẫn dùng `TaskManager` cũ). Không thêm logic vào `mod.rs`.
- `config/orchestrator_wiki.rs`, `config/validation_tests.rs`: đổi kiểu `wiki_core::*` sang `wiki::*`.
- `app/admin/knowledge/sync_http.rs`: đổi `wiki_core::SyncErrorKind`, `SyncStatus` sang `wiki::*`.
- `tools/knowledge_mcp/`:
  - Thay `wiki_mcp::ToolHost` bằng `wiki.tools()` + `wiki::tools::Policy`.
  - Timeout và giới hạn đồng thời (trước nằm trong `ToolHost`) chuyển vào `tools/knowledge_mcp/host.rs`: `Semaphore` theo `WikiMcpConfig.max_concurrency`, `tokio::time::timeout` theo `call_timeout_ms`, hủy `CancellationToken` khi hết giờ. Giữ `active_requests()` nếu Admin đang đọc.
  - `staging.rs`: `write_topic_source` qua `wiki.files().write_topic_source(..)`.
  - Lời gọi `execute_llm_tool_with_budget` trong `knowledge_mcp/mod.rs` chuyển sang `wiki.tools().call(&CallCtx { budget, .. }, ..)`.
  - Token, settings MCP, `voice_view` giữ nguyên.
- Test:
  - `app/wiki_sync/git_tests.rs` (hoặc `git/tests.rs`): `no_git_disables_sync_and_ssh_arguments_are_headless` (chuyển từ wiki-core), lệnh treo bị kill sau timeout (dùng một script `git` giả trong tempdir đặt vào đầu `PATH`), SSH env đúng khi `GitAuth::SshKey`.
  - Một test tích hợp với `git` thật: hai vault, một bare remote, ghi trang ở vault A, `run()` ở A rồi B, B thấy trang. Bỏ qua khi máy không có `git`.
  - Sửa `app/wiki_sync/tests.rs`, `tools/knowledge_mcp/tests.rs`, `app/admin/knowledge/tests.rs` cho kiểu mới, không bỏ ca test nào.

## Acceptance

- [x] `grep -rn "wiki_core\|wiki_mcp" crates/vela-server/src` không còn kết quả.
- [x] Process chỉ mở một `Wiki` writer: test mở state rồi gọi cả knowledge MCP lẫn sync, `Wiki::is_writable()` của bản dùng chung là `true` và không có `Wiki` thứ hai.
- [x] `scripts/agent-test.sh targeted wiki_sync vela-server`, `targeted knowledge_mcp vela-server`, `targeted knowledge vela-server` xanh.
- [x] Danh sách tool knowledge MCP trả cho client không đổi (so với test hiện có trong `tools/knowledge_mcp/tests.rs`).
- [x] Test tích hợp git thật xanh trên máy có `git`.
- [x] `scripts/agent-test.sh package vela-server` xanh.

## Comments

- Review fix (2026-12-06): `AppState::get_or_init_wiki` có race `get → open → set`: hai luồng mở cùng lúc thì luồng sau chỉ được reader và có thể thắng `set`. Thêm `wiki_open_lock` (mở lần đầu tuần tự) và log `wiki_open_failed` thay cho `.ok()?`. Test `concurrent_first_opens_share_one_writable_wiki`. `sync_now` trả `SyncRunError { InProgress, ShuttingDown, Sync(SyncError) }` thay vì nhét trạng thái vào `SyncError::Git(String)`.
- Shared `Wiki` vẫn chỉ mở khi `flow_wiki_engine` có: đó là cờ "knowledge bật" cho tới ticket 25 (engine bị xóa), không đổi ở đây.

- Review: single-writer-`Wiki` test and full `package vela-server` not verified here; left unticked. `targeted wiki_sync/knowledge_mcp/knowledge` pass.

## Answer

Server mở một `wiki::Wiki` (`AppState::get_or_init_wiki()`, `vault_dir` từ `config.wiki.vault_dir`, `remote(ProcessGitRemote)`), dùng chung cho knowledge MCP và Git sync; không còn `wiki_core`/`wiki_mcp` trong `crates/vela-server/src`.

- Adapter `app/wiki_sync/git/{mod,process,ssh,remote}.rs`: `ProcessGitRemote` cài `VaultRemote` (timeout lệnh, kill cả process group, SSH env headless, `GitMissing` khi không có `git`). Test: `git/tests.rs` (no-git, lệnh treo bị kill, SSH env), `git/exchange_tests.rs` (git thật, bare remote, hai vault).
- `WikiSyncService` giữ `Wiki` + `command_timeout` (60s); `to_core_config` đổi thành `to_sync_config()` + `ssh_paths()`.
- `knowledge_mcp`: `wiki.tools().with_policy(..)`; timeout bằng `timeout_at(ctx.deadline)` và hủy token con; permit đồng thời giữ ở `KnowledgeMcp`; `add_to_sources` qua `wiki.files().write_topic_source`; bỏ `update_policy` (policy dựng từ settings mỗi lần gọi). Test `shared_wiki_tests.rs` kiểm một writer duy nhất.
- Test: `targeted wiki_sync`, `targeted knowledge_mcp`, `targeted knowledge`, `package vela-server`.

Lệch: danh sách tool cho client RO giữ nguyên bằng cách ẩn `wiki_lint`/`wiki_log`/`wiki_schema` khi không có quyền ghi (catalog mới coi chúng là tool đọc). Đường dẫn thoát vault giờ trả `invalid_arguments` thay `knowledge_tool_error` (test voice_view cập nhật). `add_to_sources` không còn `docid` trong metadata; `wiki_status` của admin snapshot giờ là `{sources, pages}`. `wiki-core`/`wiki-mcp`/`llm-wiki-rs` còn trong Cargo.toml (llm_wiki còn dùng cho Admin knowledge, ticket 09).
