# 01: Khung crate `orchestrator` và `wiki`

Status: ready-for-agent

**What to build:** Hai crate rỗng trong workspace, build được, cùng một script kiểm tra ràng buộc seam để các ticket sau không vi phạm. Chưa có logic nào.

Xem spec: [Quy tắc chung](../spec.md#quy-tắc-chung-cho-mọi-ticket). TK §2 (quyết định 1, 5), §3.3 ("Crate không được có"), §5.4, §7 bước 1.

**Blocked by:** —

## Chi tiết

- `crates/orchestrator/Cargo.toml`: `name = "orchestrator"`, `publish = false`, `version/edition/license.workspace = true`. Dependency ban đầu: `tokio` (feature `sync`, `time`, `rt`, `macros`; **không** `process`), `tracing`, `thiserror`, `serde`, `serde_json`, `async-trait`, `tokio-util`. Khai feature rỗng `test-support = []`.
  - Không dùng `tokio.workspace = true` vì workspace bật `process`. Khai version tokio trực tiếp (cùng version với workspace) và liệt kê feature.
- `crates/wiki/Cargo.toml`: `name = "wiki"`, `publish = false`. Dependency ban đầu: `tracing`, `thiserror`, `serde`, `serde_json`. Khai feature `mcp = []` và `test-support = []` (ticket 05, 07 điền nội dung). Dependency khác do ticket cần nó thêm (spec, quy tắc Dependency).
- `src/lib.rs` mỗi crate: một doc comment ngắn nói crate làm gì, không có item nào khác.
- Thêm `crates/orchestrator`, `crates/wiki` vào `members` trong `Cargo.toml` gốc. Không xóa member nào.
- Script `scripts/check-crate-seams.sh` (bash, chạy từ gốc repo, exit khác 0 khi vi phạm). Kiểm tra trên `crates/orchestrator/src` và `crates/wiki/src` (trừ `crates/wiki/src/bin/`):
  - không có `std::env::var`, `env::var(`, `dotenv`;
  - không có `std::process::Command`, `tokio::process`;
  - không có `axum`, `tracing_subscriber`;
  - `crates/orchestrator/Cargo.toml` và `crates/wiki/Cargo.toml` (cả `[dependencies]` lẫn optional) không có chuỗi `"process"` trong feature của tokio, và không có `tokio.workspace = true` / `tokio = { workspace = true`;
  - `crates/wiki/Cargo.toml` không phụ thuộc `orchestrator`, và ngược lại.
  - In tên file và dòng vi phạm, tối đa 20 dòng.
- Thêm gọi script vào `scripts/agent-test.sh full` (trước bước cargo) nếu script có cơ chế pre-check; nếu không thì để chạy tay và ghi vào `CONTRIBUTING.md` một dòng.

## Acceptance

- [ ] `scripts/agent-test.sh check orchestrator` và `scripts/agent-test.sh check wiki` xanh.
- [ ] `scripts/agent-test.sh check` (workspace) xanh.
- [ ] `scripts/check-crate-seams.sh` exit 0 trên code hiện tại; thêm tạm `std::process::Command` vào `crates/wiki/src/lib.rs` thì exit 1 và in đúng dòng (thử tay, không commit).
- [ ] `scripts/agent-test.sh run -- cargo tree -p orchestrator -e features -i tokio` không có feature `process` do `orchestrator` bật.
- [ ] Thêm tạm `tokio = { workspace = true }` vào `crates/wiki/Cargo.toml` thì script exit 1 (thử tay, không commit).

## Comments
