# spawn_tool_call và async_call.rs

Type: task
Status: ready-for-agent
Blocked by: 01

## Scope

Giai đoạn 2 của [spec](../spec.md), mục 3.2 trong [thiết kế](../../../docs/tool-round-dispatch-redesign.md). Không đổi hành vi.

- Tạo `session/actor/tools/async_call.rs` với `AsyncCallSpec`, `ToolSource` và `SessionActor::spawn_tool_call`.
- Chuyển `drain_async_call_completions` từ `external.rs` sang file này.
- `AsyncCallCompletion` chở `ToolOutcome` và `ToolSource`; xoá `AsyncToolOutcome` và trường `server_key`.
- Chuyển System, External và Wiki sang `spawn_tool_call`. Memory và Reminder cũng chuyển sang, nhưng với `budget` bằng toàn bộ budget còn lại của round và giữ nguyên code hiện có, để ticket này không đổi hành vi; deadline thật thuộc ticket 03.
- Việc sau completion riêng của từng họ (`note_memory_receipt`, telemetry External khi completion đến muộn) nằm trong một `match completion.source` duy nhất ở drain.
- Telemetry `call_cancelled` của External nằm trong future của External, không thêm hook vào `spawn_tool_call`.
- Log `*_completed` của Memory và Wiki nằm trong future của từng adapter; `spawn_tool_call` không log tên tham số hay nội dung.

Task Suite và Device MCP không đổi trong ticket này.

## Acceptance

- Chỉ `async_call.rs` gọi `runtime.spawn` cho tool call và gán `batch.in_flight` (trừ `job.rs`).
- `external.rs` không còn nhắc tới System, Memory hay Reminder.
- Test mới qua interface của `spawn_tool_call`: hết budget trả `spec.timed_out` và round đi tiếp; huỷ turn không sinh completion; completion sai `generation` hoặc `call_id` bị bỏ; không có turn trả `spec.unavailable`.
- Xanh: `targeted actor::tools vela-server`, `targeted tool_round_executor vela-server`, `targeted external_mcp vela-server`, `targeted web_assistant vela-server`.
