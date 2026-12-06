# 07: `wiki`: binary `wiki-mcp` sau feature `mcp`

Status: resolved

**What to build:** Binary MCP stdio nằm trong crate `wiki`, chỉ build khi bật feature `mcp`, phục vụ catalog của ticket 06 với timeout và giới hạn đồng thời của MCP.

Xem spec: [Kiểm tra cuối](../spec.md#kiểm-tra-cuối-sau-ticket-26). TK §5.1 (`bin/wiki-mcp.rs`), §5.4.

**Blocked by:** 06

## Nguồn

- `crates/wiki-mcp/src/bin/wiki-mcp.rs` (146 dòng), `crates/wiki-mcp/src/host.rs` (phần semaphore, timeout, `active_requests`, `update_policy`).
- `crates/wiki-mcp/tests/stdio.rs` (170 dòng).
- Feature `rmcp` mà wiki-mcp đang bật: `crates/wiki-mcp/Cargo.toml`.

## Chi tiết

- `crates/wiki/Cargo.toml`:
  ```toml
  [features]
  mcp = ["dep:rmcp", "dep:tokio-util"]   # cộng các dep chỉ binary cần

  [[bin]]
  name = "wiki-mcp"
  path = "src/bin/wiki-mcp.rs"
  required-features = ["mcp"]

  [[test]]
  name = "mcp_stdio"
  path = "tests/mcp_stdio.rs"
  required-features = ["mcp"]
  ```
  Nếu ticket 06 đã đưa `tokio-util` vào dependency thường thì bỏ khỏi feature.
- `rmcp` là optional dependency với đúng feature binary stdio cần (`server`, `transport-io`). Build mặc định không có `rmcp`.
- Binary: đọc tham số dòng lệnh (vault path, `--allow-write`, timeout, concurrency, max result chars) như bản cũ. Được đọc tham số dòng lệnh và cấu hình logging vì đây là binary, không phải lib (`scripts/check-crate-seams.sh` đã bỏ qua `src/bin/`). Không đọc config file của server.
- Timeout và concurrency nằm trong binary: `tokio::sync::Semaphore` với `max_concurrency`, `tokio::time::timeout(call_timeout, tools.call(..))`, hết giờ thì hủy `CancellationToken` và trả `ToolError::Timeout`.
- Binary mở `Wiki` không có `.remote` (không sync) và dùng `Policy::mcp_default()`.
- Chuyển `crates/wiki-mcp/tests/stdio.rs` thành `crates/wiki/tests/mcp_stdio.rs`. Test dùng `env!("CARGO_BIN_EXE_wiki-mcp")`.
- Phần test timeout/concurrency mà ticket 06 để lại: viết ở đây, chạy trên hàm phục vụ của binary (tách hàm `serve_call` có thể test, không cần process).
- `README` hoặc doc comment ở đầu binary: lệnh cài `cargo install --path crates/wiki --features mcp`.
- Chưa xóa `crates/wiki-mcp` (ticket 10).

## Acceptance

- [x] `scripts/agent-test.sh check wiki` (không feature) xanh và `cargo tree -p wiki -e normal` không có `rmcp`.
- [x] `scripts/agent-test.sh run -- cargo test -p wiki --features mcp --test mcp_stdio --quiet` xanh. (Nếu `agent-test.sh` có cách truyền feature cho `targeted`, dùng cách đó.)
- [x] `mcp_stdio`: `list_tools` trả đúng 15 tên như `crates/wiki-mcp/tests/stdio.rs` đang kiểm tra.
- [x] `call_times_out_and_cancels`: tool chậm (vault giả lập chậm qua hook test) vượt timeout → `ToolError::Timeout`.
- [x] `concurrency_limit_is_enforced`.
- [x] `scripts/agent-test.sh run -- cargo build -p wiki --features mcp --bin wiki-mcp` xanh.

## Comments

## Answer

`crates/wiki/src/bin/wiki-mcp/` (`main.rs`, `args.rs`, `handler.rs`, `limits.rs`, `tests.rs`) sau feature `mcp` (`dep:rmcp` optional chỉ `server`+`transport-io`, bật thêm `tokio/{time,macros,rt-multi-thread}`); `tests/mcp_stdio.rs` (3 test, 15 tool). `Limits::run`/`serve_call` giữ semaphore + `tokio::time::timeout`, hết giờ hủy token và trả `ToolError::Timeout`; test `call_times_out_and_cancels`, `concurrency_limit_is_enforced` chạy trong bin (`cargo test -p wiki --features mcp --bin wiki-mcp`). Cờ: `--vault`, `--allow-write`, `--timeout-secs`, `--max-concurrency`, `--max-result-chars`. `cargo tree -p wiki -e normal` không có `rmcp`; clippy `-D warnings`, `check-crate-seams.sh` sạch.

Lệch: bin nằm ở `src/bin/wiki-mcp/main.rs` (thư mục, để tách file <300 dòng) thay vì `src/bin/wiki-mcp.rs`; tên tool thật là `wiki_patch_file`, `wiki_ingest_source`, `wiki_file_synthesis`; `rmcp` dev-dependency thêm `client`+`transport-child-process`.
