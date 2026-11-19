# 06 — `ServerToolHost` và System MCP

Status: resolved
Type: task
Blocked by: 02, 03

## Bối cảnh

Tài liệu thiết kế mục 6; invariant M5, M7. `SystemMcp` đã là lõi không phụ thuộc transport, với hai adapter: Voice Session (`dispatch_system_tool`) và `/mcp/system`.

## Việc cần làm

1. Tạo `tools/host.rs` với trait `ServerToolHost`, `HostContext` và `HostRoute` (theo thiết kế). `HostContext` mang caller, quyền (grants hoặc access), `revoked`, `cancellation`, `deadline`.
2. `SystemMcp` implement `ServerToolHost`. Ánh xạ `SystemToolContext` sang `HostContext` (hoặc thay hẳn, nếu diff vẫn nhỏ). Lỗi trả `ToolFailure` (ticket 03); code giữ nguyên.
3. `ToolRoute::Host(HostRoute)` thay nhánh System. Với System: `requires_llm_continuation = false`, `budget_cap = None`, `max_result_chars = max_tool_result_chars` như hiện nay.
4. Thêm một hàm actor duy nhất `dispatch_host_tool(call, route, budget)`: gán cancellation và deadline `min(budget, budget_cap)`, gọi `host.call_tool`, ánh xạ `Ok` qua `ToolOutcome::from_server_json(value, max_result_chars)`, rồi `spawn_tool_call` với `ToolSource` tương ứng. Xoá `session/actor/tools/system.rs`.
5. `resolve_system_mcp` (`websocket/admission.rs`) trả `HostRoute` thay `SessionSystemMcp`. Xoá `SessionSystemMcp`.
6. `/mcp/system` vẫn dùng `Adapter` hiện tại ở ticket này, nhưng gọi qua trait. Ticket 09 thay bằng `McpEndpoint<H>`.

## Acceptance

- [x] `rg "SessionSystemMcp" crates/vela-server/src` không còn kết quả.
- [x] Test hiện có của System MCP (`tools/system_mcp/tests.rs`, `authority_tests.rs`, `tests/web_assistant/system_mcp.rs`, `app/mcp_server/tests.rs`) PASS không sửa assertion.
- [x] `targeted system_mcp vela-server`, `targeted web_assistant vela-server`, `targeted mcp_server vela-server` PASS; sau đó `package vela-server`.

## Comments

- Implemented the shared `ServerToolHost` seam and migrated System MCP admission and dispatch. The trait keeps `Result<Value, ToolFailure>`; to preserve System MCP's existing common error codes, ticket 03's central `ToolFailure` now also represents `CommonFailure::{InvalidArguments, ResourceNotFound, ResultTooLarge}` while `.code()` retains the established values.
- Verification passed: targeted `system_mcp`, `web_assistant`, `mcp_server`, and `package vela-server` (package used serialized, stripped artifacts and `RUST_TEST_THREADS=1` after disk pressure and a load-sensitive timeout on the first package run).
