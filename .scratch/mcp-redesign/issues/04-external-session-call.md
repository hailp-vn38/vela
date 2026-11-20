# 04 — `SessionExternalMcp::call` và `ToolAuthority`

Status: resolved
Type: task
Blocked by: 02

## Bối cảnh

Tài liệu thiết kế mục 7; invariant M8. Hiện actor gọi `client.call_tool_guarded(&limiter, &tool, &args, budget, &guard)`. `guard` là `Option` được gán sau khi dựng. `ExternalMcpClient` đọc thẳng `guard.database.tool_security.publication`.

## Việc cần làm

1. Thêm trait `ToolAuthority` (`tools/external_mcp/authority.rs`) với `begin(server_key, original_name) -> Option<AuthorityPermit>` và `close_token()`. `AuthorityPermit` giữ read guard của khoá publication. `ExternalToolGuard` implement trait này.
2. `ExternalMcpClient` nhận `&dyn ToolAuthority` thay cho `ExternalToolGuard`. Bỏ mọi `use crate::database` khỏi `client.rs`. Giữ đúng thứ tự trong M8: lấy permit của limiter → `authority.begin` → poll operation lần đầu → nhả permit của authority → chờ response với `min(budget, call_timeout)`.
3. `SessionExternalMcp::new(servers, authority)`. Bỏ field `guard`. Thêm `call(server, tool, args, budget)`.
4. `ResolvedExternalMcp`: các field `client`, `limiter`, `tools` thành private; thêm accessor chỉ khi caller ngoài module cần.
5. `ToolRoute::External { server: usize, tool: usize }`. `dispatch_external_tool` trong actor chỉ còn telemetry, `CancellationTelemetry` và `spawn_tool_call(… catalog.external().call(…))`.
6. Xoá kiểu `ToolOrigin` trong `registry.rs`. `SessionExternalMcp.routes` map tên tới `(server, tool)`. Sửa doc comment ở đầu `registry.rs`: tool Device dùng tên gốc đã sanitize, không phải `self.<tool>`.
7. Test cho `SessionExternalMcp::call` với một `ToolAuthority` giả: từ chối → `ToolUnavailable` và không gửi request; cho phép → đúng một request.

## Acceptance

- [x] `rg "database::" crates/vela-server/src/tools/external_mcp/client.rs` không còn kết quả.
- [x] `rg "ToolOrigin" crates/vela-server/src` không còn kết quả.
- [x] Không còn đường nào dựng `SessionExternalMcp` mà không có authority (trừ `Default` cho catalog rỗng, khi đó không có route nào).
- [x] `targeted external_mcp vela-server`, `targeted external_mcp_admission vela-server`, `targeted tool_round_executor vela-server` PASS; sau đó `package vela-server`.

## Comments

## Answer

Implemented `ToolAuthority` and authority permits, moved External MCP authorization into `SessionExternalMcp::call`, and routed actor calls through stable `(server, tool)` indexes. Made resolved client/limiter/tools private with accessors, removed `ToolOrigin`, and updated the Device MCP naming documentation. Added denied/allowed authority tests; denial sends no request and allowance sends exactly one.

Validation via `scripts/agent-test.sh`:

- `targeted external_mcp`: PASS (10 library tests and 2 admission tests in the filtered selection).
- `targeted external_mcp_admission`: PASS (22 tests).
- `targeted tool_round_executor`: PASS (12 tests).
- `package vela-server`: PASS (wrapper completed in 2467s).
