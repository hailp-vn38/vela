# ToolTarget và BuiltinTool::from_name

Type: task
Status: ready-for-agent
Blocked by: 01

## Scope

Giai đoạn 4 của [spec](../spec.md), mục 3.3 trong [thiết kế](../../../docs/tool-round-dispatch-redesign.md). Không đổi hành vi.

- Thêm `BuiltinTool::from_name` vào `tools/builtin.rs`; tên reminder cũ vẫn ra `Reminder`. `is_builtin_tool_name` gọi qua nó.
- Thêm `ToolTarget::delivery` và `ToolTarget::requires_llm_continuation`.
- `ToolBatchState` thêm `targets: Vec<Option<ToolTarget>>`, resolve một lần ở `start_tool_batch`.
- `round_result_delivery` thành một `fold` trên `targets`; `finish_tool_batch` dùng `requires_llm_continuation`; `dispatch_next_tool` và `record_tool_call` lấy target từ batch.
- `available_llm_tools` gom ba vòng lọc Device, External, System qua một bộ lọc.

Trước khi sửa: đối chiếu từng ô của bảng trong mục 3.3 với `round_result_delivery` và `finish_tool_batch` hiện tại. Bảng được chép từ code nhưng chưa kiểm bằng test; nếu lệch thì code hiện tại là đúng và sửa bảng trong thiết kế.

Giữ nguyên: Task Suite chỉ resolve khi có `job_submit`; tên Memory resolve cả khi Memory tắt (để trả `memory_disabled`); tên reminder cũ bị lọc khỏi định nghĩa gửi cho LLM.

## Acceptance

- Chuỗi `is_task_suite_tool_name || is_reminder_tool_name || is_memory_tool_name || is_wiki_tool_name` không còn trong `catalog.rs` và `round.rs`.
- `resolve_tool` được gọi một lần cho mỗi call trong một round.
- Test bảng mới cho `delivery` và `requires_llm_continuation`, một dòng mỗi họ, và cho `BuiltinTool::from_name` gồm tên reminder cũ.
- Xanh: `targeted actor::tools vela-server`, `targeted tool_round_executor vela-server`, `targeted exit_intent vela-server`, rồi `full`.
