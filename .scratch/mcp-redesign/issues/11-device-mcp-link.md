# 11 — `DeviceMcpLink`: Device qua `spawn_tool_call`

Status: ready-for-agent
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

- [ ] D1–D9 PASS, chỉ đổi hai hằng code.
- [ ] `rg "PendingMcpKind::ToolCall" crates/vela-server/src` không còn kết quả.
- [ ] Reference Client MCP Gate: `targeted device_mcp vela-server` và `targeted protocol_e2e vela-server` PASS.
- [ ] `targeted tool_round_executor vela-server` PASS; sau đó `package vela-server`.

## Comments
