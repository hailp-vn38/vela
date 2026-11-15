# Khảo sát Task Suite

Type: research
Status: resolved
Blocked by: 02

## Question

Task Suite hoàn tất qua `job_mailbox` (`complete_job_submit`, `expire_job_submit`, `PendingJobSubmit` trong `session/actor/tools/job.rs`), không qua mailbox `async_calls`. Có nên chuyển nó sang `spawn_tool_call` không?

Cần trả lời:

- `job_mailbox` có lý do tồn tại riêng không (ADR 0113, 0134): durable id, receipt, kết quả đến sau khi round kết thúc?
- `expire_job_submit` khác gì deadline của `spawn_tool_call`?
- Nếu chuyển, bất biến nào của Agent Job có nguy cơ vỡ?

## Acceptance

Một câu trả lời dưới `## Answer`: chuyển (kèm ticket task mới) hoặc giữ nguyên (kèm lý do, và cập nhật giai đoạn 5 trong [thiết kế](../../../docs/tool-round-dispatch-redesign.md)). Không sửa code trong ticket này.

## Answer

**Giữ Task Suite trên đường `job_mailbox`; không tạo ticket chuyển nó sang `spawn_tool_call`.**

- `job_mailbox` là `WeakSender` tới ingress `SessionEvent` của chính Voice Session, không phải một hàng đợi kết quả task riêng. `JobSubmitCompleted` mang `session_id`, `turn_id`, `generation`, `tool_call_id` và raw outcome; `complete_job_submit` chỉ nhận nó khi toàn bộ các khóa còn khớp với `job_pending` và call in-flight hiện tại.
- Sự kiện này trả lời câu hỏi “đã tạo Task chưa?” TaskFlow trả raw submission receipt, thường kèm `task_id`, sau khi thao tác tạo đã commit. Task tiếp tục chạy độc lập sau khi round/Voice Session kết thúc; tiến độ và kết quả Task thuộc `TaskManager`/TaskFlow và các projection Admin, không được gửi như một completion về round cũ. ADR 0113 đã là kiến trúc lịch sử; ADR 0127 mô tả Task Suite hiện tại. ADR 0134 áp dụng cho journal của các Tool Operation resumable bên trong TaskFlow, không biến `job_mailbox` thành kênh hoàn tất Task.
- Có hai deadline. `VoiceTaskSubmit::execute` bọc `execute_raw_scoped` bằng `timeout(budget, ...)`; hết budget trả `submission_outcome_unknown`, vì việc submit có thể đã commit. `expire_job_submit` là watchdog phía actor, với hạn `budget + 1s`, để dọn pending và terminalize ToolCall nếu receipt event không vào ingress sau khoảng ân hạn. Worker còn giới hạn `mailbox.send` trong 250 ms. Watchdog này không huỷ hay rollback Task đã tạo. `spawn_tool_call` đặt deadline trực tiếp lên future chung và gửi `ToolOutcome` vào async-call mailbox; dùng nó ở đây có thể chạy đua với timeout của `VoiceTaskSubmit` và làm mất raw receipt nếu không tái tạo các bảo đảm trên.
- Chuyển sang seam chung sẽ phải giữ nguyên các bất biến: không retry submit khi outcome chưa rõ; không gắn completion muộn vào round/turn khác; chỉ trả receipt cho đúng call của đúng session/generation; giữ nguyên requester `TaskScope` server xác lập; không diễn giải timeout hoặc turn cancellation thành Task thất bại/hủy. Đặc biệt, receipt xác nhận việc tạo Task, không xác nhận Task đã hoàn thành.

Vì vậy giai đoạn 5 giữ đường Task Suite riêng. Chuyển nó sang seam chung không tạo thêm leverage, còn buộc phải nhân đôi contract raw receipt và lifecycle của durable Task.

## Comments

- 2026-11-15 — Merged as `16ef4569`. Ticket answered “keep separate”; stage 5 now says Task Suite retains `job_mailbox`, and ADR 0148 no longer treats this as pending the research conclusion. No code or tests were changed for this research ticket.
