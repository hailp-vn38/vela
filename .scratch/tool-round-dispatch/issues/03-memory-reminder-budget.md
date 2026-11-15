# Budget cho Memory và Reminder

Type: task
Status: ready-for-agent
Blocked by: 02

## Scope

Giai đoạn 3 của [spec](../spec.md), mục 3.2 trong [thiết kế](../../../docs/tool-round-dispatch-redesign.md).

Bước đầu, trước khi sửa code: đọc `services/memory` và reminder handle (`services/task_flow`) để xác định chúng đã có timeout riêng chưa. Ghi kết quả dưới `## Answer`. Nếu đã có thì deadline ở tầng round là `min` của hai giá trị.

## Answer

- `MemoryContext::apply` không có deadline riêng cho từng lần gọi. Lệnh ghi chạy trong task Tokio riêng, nên hết budget của round có thể dừng chờ trong khi lệnh ghi vẫn tiếp tục; vì vậy phải trả `memory_outcome_unknown` và không tạo Memory Receipt. Deadline 150 ms của lần nạp context đầu tiên chỉ áp dụng cho việc nạp context, không phải thao tác của tool.
- `SessionReminderTools::execute` không có timeout riêng cho từng lần gọi; hàm chờ trực tiếp các thao tác reminder. Do đó, Tool Execution Budget của round là deadline duy nhất cho lời gọi tool.
- `TaskToolSuite::execute` đã nhận budget và áp dụng timeout cho thao tác gửi yêu cầu. Caller cần truyền `min(budget của round, 5s)` thay vì đọc đồng hồ của round bên trong `job.rs`.

- `execute_builtin_tool` nhận `budget` từ `dispatch_next_tool` và truyền cho Memory, Reminder, Wiki, Task Suite.
- Wiki dùng `budget.min(WIKI_CALL_BUDGET)`, Task Suite dùng `budget.min(5s)`, thay cho việc tự đọc `tool_rounds.remaining()`.
- Memory hết budget trả `memory_outcome_unknown`. Lệnh ghi chạy trong task riêng của `apply` nên không bị huỷ; kết quả này không được tính là Memory Receipt.
- Reminder hết budget trả `reminder_outcome_unknown` (user xác nhận 2026-11-15). Cùng luật với Memory: không rõ kết quả, không phải thất bại.

Quyết định nền: [ADR 0148](../../../docs/adr/0148-uniform-tool-result-and-bounded-async-tool-calls.md), điểm 3 và 4.

## Behaviour changes

Memory và Reminder có deadline ở tầng round; trước đây một call treo sẽ giữ round cho tới khi turn bị huỷ.

## Acceptance

- Không adapter nào trong `session/actor/tools/` còn gọi `tool_rounds.remaining()`.
- Test mới: Memory write hết budget trả `memory_outcome_unknown` và không ghi nhận Memory Receipt; Reminder hết budget trả `reminder_outcome_unknown`; round đi tiếp sang call kế.
- Định nghĩa **Tool Execution Budget** trong `CONTEXT.md` được sửa theo ADR 0148 (qua skill `domain-modeling`).
- Prompt hướng dẫn Agent nói thật khi nhận `*_outcome_unknown`.
- Prompt hoặc tài liệu nào liệt kê code lỗi của Memory/Reminder được cập nhật.
- Xanh: `targeted memory vela-server`, `targeted reminder vela-server`, `targeted wiki vela-server`, `targeted actor::tools vela-server`.
