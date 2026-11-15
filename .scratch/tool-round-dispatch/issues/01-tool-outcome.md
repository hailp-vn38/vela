# ToolOutcome và một complete_tool_call

Type: task
Status: ready-for-agent
Blocked by:

## Scope

Giai đoạn 1 của [spec](../spec.md), mục 3.1 trong [thiết kế](../../../docs/tool-round-dispatch-redesign.md).

- Thêm `ToolOutcome` vào `tools/round.rs` với `failed`, `from_server_json`, `to_tool_result`. `to_tool_result` là nơi duy nhất sinh chuỗi ToolResult.
- Thêm `device_outcome(value, max_chars)` vào `session/actor/mcp.rs`, gom `parse_device_direct_response`, `redact_photo_data_from_tool_result`, `normalize_tool_result` và `log_action_envelope_shape`.
- Thay `external_tool_result` và `external_tool_error_result` bằng `From<Result<&ExternalToolOutcome, ExternalMcpError>> for ToolOutcome`. Giữ `external_tool_error_class`.
- Gộp `complete_tool_call`, `complete_external_tool_call`, `complete_builtin_tool_call` thành `complete_tool_call(call, ToolOutcome)`.
- `drain_async_call_completions` chuyển từng `AsyncToolOutcome` sang `ToolOutcome` tại chỗ, bỏ envelope MCP giả. Chưa đổi kiểu của mailbox (việc đó thuộc ticket 02).
- Chuyển nhánh riêng của Task Suite (`voice_rejection`, ghi nguyên JSON) ra khỏi `complete_tool_call`, vào `job.rs`.

## Behaviour changes

Quyết định nền: [ADR 0148](../../../docs/adr/0148-uniform-tool-result-and-bounded-async-tool-calls.md), điểm 1 và 2.

- Lỗi External: `{"error":"<class>"}` thành `{"ok":false,"code":"<class>","content":"","truncated":false}`. Cập nhật assertion ở `tools/round.rs` (test gần dòng 174) và `tests/tool_round_executor/failure.rs:42`, cùng doc comment đầu `tools/round.rs`.
- Kết quả System và builtin không còn tạo direct response khi chứa `{"action":"RESPONSE","response":…}`.

Ngoài hai điểm trên, chuỗi ToolResult của mọi nguồn phải giữ nguyên từng byte.

## Acceptance

- Chỉ còn một hàm hoàn tất call trong `session/actor/tools/`.
- Test mới: kết quả System chứa action RESPONSE không tạo direct response; kết quả Device cùng nội dung vẫn tạo; mọi nguồn lỗi sinh cùng hình dạng JSON.
- Xanh: `targeted actor::tools vela-server`, `targeted actor::mcp vela-server`, `targeted tools::round vela-server`, `targeted tool_round_executor vela-server`, `targeted external_mcp vela-server`, `targeted exit_intent vela-server`.
