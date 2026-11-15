# Tool round dispatch

Status: ready-for-agent

Thiết kế đầy đủ nằm ở [docs/tool-round-dispatch-redesign.md](../../docs/tool-round-dispatch-redesign.md). File này chỉ ghi phạm vi, bất biến và tiêu chí hoàn thành; khi hai bên lệch nhau thì tài liệu thiết kế là nguồn đúng.

## Problem Statement

Tầng ghép nối tool trong `SessionActor` rải cùng một kiến thức ra nhiều nơi:

- Khuôn "async tool call" bị chép tay ở sáu adapter và lệch nhau về budget; Memory và Reminder không có deadline ở tầng round.
- Việc phân loại họ builtin lặp ở năm chỗ, nên thêm một họ mới phải sửa năm đến sáu chỗ.
- Có ba đường hoàn tất với ba hình dạng kết quả; kết quả System và builtin đi qua bộ nhận diện direct response viết cho Device MCP.
- Mailbox chung của mọi call async nằm trong adapter External.

## Solution

Ba module nhỏ về interface, theo mục 3 của thiết kế:

- `ToolOutcome`: một hình dạng kết quả và một `complete_tool_call`.
- `spawn_tool_call`: một seam cho mọi call bất đồng bộ, mang deadline từ budget của round.
- `ToolTarget` tự trả lời về delivery và việc có cần LLM tiếp lời; target được resolve một lần mỗi round.

## Scope

Trong phạm vi: `crates/vela-server/src/session/actor/tools/`, `session/actor/mcp.rs`, `tools/round.rs`, `tools/builtin.rs` và test đi kèm.

Ngoài phạm vi: interface của `tools/external_mcp`, `tools/system_mcp`, `tools/knowledge_mcp`, crate `wiki-mcp`, và các crate thư viện trên crates.io.

## Invariants

Phải giữ nguyên qua mọi ticket (mục 1 của thiết kế):

- Thực thi tuần tự theo thứ tự model trả về, tối đa một call in-flight (ADR 0029, 0060).
- Catalog của session bất biến trong suốt session.
- Không retry một call đã gửi đi.
- Completion đến muộn bị bỏ, không khởi động lại LLM.
- `completed_calls` và `results` chỉ được ghi ở `record_tool_call`.
- Tham số và kết quả của Memory, Wiki không được log (ADR 0024).
- Admission gate đóng thì không bắt đầu call mới.

## Decisions

- Lỗi External dùng chung hình dạng `{"ok":false,"code":…,"content":"","truncated":false}` (user quyết định 2026-11-15).
- Memory và Reminder hết budget trả `memory_outcome_unknown` và `reminder_outcome_unknown` (user xác nhận 2026-11-15).
- Các quyết định trên được ghi thành [ADR 0148](../../docs/adr/0148-uniform-tool-result-and-bounded-async-tool-calls.md), mở rộng ADR 0060 (user giao agent quyết định 2026-11-15).
- Không đặt định danh theo tên firmware hay nhà cung cấp thiết bị; dùng `device_*`, `direct_response`, `action_response` (user quyết định 2026-11-15, đã áp dụng cho `mcp.rs`).

## Open Questions

- Memory và Reminder đã có timeout bên trong service chưa? Trả lời trong ticket 03.
- Task Suite có chuyển sang seam chung không? Ticket 05.

## Tickets

| # | Ticket | Blocked by |
|---|--------|-----------|
| 01 | [ToolOutcome và một complete_tool_call](issues/01-tool-outcome.md) | |
| 02 | [spawn_tool_call và async_call.rs](issues/02-spawn-tool-call.md) | 01 |
| 03 | [Budget cho Memory và Reminder](issues/03-memory-reminder-budget.md) | 02 |
| 04 | [ToolTarget và BuiltinTool::from_name](issues/04-tool-target.md) | 01 |
| 05 | [Khảo sát Task Suite](issues/05-task-suite-research.md) | 02 |

## Definition of Done

- Ticket 01 đến 04 ở trạng thái `resolved`.
- Trong `session/actor/tools/` chỉ còn một hàm hoàn tất call và một chỗ spawn call async.
- Chuỗi `is_task_suite || is_reminder || is_memory || is_wiki` không còn trong `catalog.rs` và `round.rs`.
- `scripts/agent-test.sh full` xanh.

## Testing

Chỉ chạy qua `scripts/agent-test.sh`, test hẹp trước (`targeted <filter> vela-server`), sau đó `package vela-server`, cuối cùng `full`. Danh sách test ở mục 6 của thiết kế.
