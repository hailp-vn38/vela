# spawn_tool_call và async_call.rs

Type: task
Status: resolved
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

## Comments

- 2026-11-15 — Merged as `e12674c4` from `feat/tool-round-dispatch-02-async-call`. Added `async_call.rs` as the owner of spawn, per-turn cancellation, deadline, completion mailbox, late-completion handling, and source-specific post-completion behavior. System, External, Wiki, Memory, and Reminder use the seam; Task Suite and Device MCP remain outside it.
- The ticket wording said Memory/Reminder should have no behavior change while also requiring them to use a seam that always enforces its budget. Their full remaining round budget now bounds the wait, with the already accepted `memory_outcome_unknown` and `reminder_outcome_unknown` codes. Ticket 03 retains the receipt, continuation, prompt, and glossary acceptance work.
- Wrapper gates passed after integration: `actor::tools` (72, 1 ignored), `tool_round_executor` (12), `external_mcp` (10 unit + 2 integration), and `web_assistant` (7). Scoped Rust formatting and staged whitespace checks passed. The package-wide format check reported pre-existing differences in Memory files outside this ticket; those files were restored unchanged.
