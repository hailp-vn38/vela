# 11 — `DeviceMcpLink`: Device qua `spawn_tool_call`

Status: resolved
Type: task
Blocked by: 02, 10

## Bối cảnh

Tài liệu thiết kế mục 4; ADR-0157 quyết định 3–4; invariant M5, M6, M10. Hiện Device có cơ chế in-flight riêng: `DeviceMcpState.pending`, `expire_mcp_requests` và `cancel_pending_mcp_turn` trong `session/actor/mcp.rs`.

## Việc cần làm

1. Tạo `tools/device_mcp/` gồm:
   - `wire.rs`: nội dung hiện tại của `tools/device_mcp.rs`;
   - `outcome.rs`: chuyển `device_outcome` và các hàm phụ từ `session/actor/mcp.rs`;
   - `link.rs`: `DeviceMcpLink` với `begin_call` và `on_incoming`.
   `link.rs` giữ trạng thái discovery và `HashMap<McpRequestId, oneshot::Sender<DeviceReply>>`.
2. `dispatch_device_mcp_tool`:
   - gọi `link.begin_call`;
   - gửi `McpOutgoing` qua `send_turn_control`; gửi lỗi thì `fail_speech_delivery` như hiện nay;
   - `spawn_tool_call` với future đọc `rx` rồi chạy `device_outcome(value, max_tool_result_chars)`, budget `min(mcp.call_timeout, budget)`, và `ToolSource::Device`.
3. `on_mcp_message` chuyển response của `tools/call` vào sender tương ứng. Sender đã bị drop (call hết hạn hoặc bị huỷ) thì bỏ qua.
4. `expire_mcp_requests` chỉ còn xử lý request discovery. Bỏ việc giữ `ToolCall` trong `PendingMcpKind`. Huỷ turn không còn cần `cancel_pending_mcp_turn` cho tool call; xoá hàm nếu không còn việc.
5. Đổi code: `timeout` thành `device_tool_timeout`; `mcp_unavailable` và `request_id_exhausted` thành `device_tool_unavailable`. Sinh qua `ToolFailure` (ticket 03). Cập nhật hai hằng trong test của ticket 10, cùng mọi test và prompt còn nhắc code cũ (`rg '"timeout"|mcp_unavailable|request_id_exhausted' crates/vela-server prompts`; bỏ qua các chỗ không phải Device như `app/admin/knowledge/ask.rs` và `external_mcp/diagnostic.rs`).
6. `drain_async_call_completions` ghi `async_tool_late_response_discarded` cho Device như các nguồn khác.

## Acceptance

- [x] D1–D9 PASS, chỉ đổi hai hằng code.
- [x] `rg "PendingMcpKind::ToolCall" crates/vela-server/src` không còn kết quả.
- [x] Reference Client MCP Gate: `targeted device_mcp vela-server` và `targeted protocol_e2e vela-server` PASS.
- [x] `targeted tool_round_executor vela-server` PASS; sau đó `package vela-server`.

## Comments

- 2026-11-19: `targeted device_mcp` PASS (13/13), `targeted protocol_e2e` PASS (6/6), `targeted tool_round_executor` PASS (12/12), `package vela-server` PASS (serial, stripped profiles, `RUST_TEST_THREADS=1`, 1365s). `PendingMcpKind::ToolCall`, `DeviceMcpState`, và `cancel_pending_mcp_turn` không còn trong source. Hai mã kỳ vọng D4/D7 đổi thành `device_tool_timeout` và `device_tool_unavailable`. Lượt compile đầu của targeted gặp lỗi visibility từ sibling modules; sau khi giới hạn API trong `session::actor`, targeted pass. Lượt package đầu gặp lỗi compile do test dựng `DeviceMcpLink` bằng struct update với các field correlation private; fixture chuyển sang actor test factory, targeted và package chạy lại pass.
- 2026-11-19 review fix: response Device đến sau khi receiver bị huỷ được phân loại `LateDiscarded` và log `async_tool_late_response_discarded` không kèm arguments/result. Tombstone correlation bounded ở 64 ID; kiểm thử receiver drop trước/sau reap, response live và giới hạn tombstone đều PASS. Red test xác nhận API chưa tồn tại; green `targeted device_mcp` PASS (13/13), `package vela-server` PASS (serial, stripped profiles, `RUST_TEST_THREADS=1`). `cargo fmt --all` và wrapper `git diff --check` PASS.
