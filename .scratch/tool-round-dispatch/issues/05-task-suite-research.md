# Khảo sát Task Suite

Type: research
Status: ready-for-agent
Blocked by: 02

## Question

Task Suite hoàn tất qua `job_mailbox` (`complete_job_submit`, `expire_job_submit`, `PendingJobSubmit` trong `session/actor/tools/job.rs`), không qua mailbox `async_calls`. Có nên chuyển nó sang `spawn_tool_call` không?

Cần trả lời:

- `job_mailbox` có lý do tồn tại riêng không (ADR 0113, 0134): durable id, receipt, kết quả đến sau khi round kết thúc?
- `expire_job_submit` khác gì deadline của `spawn_tool_call`?
- Nếu chuyển, bất biến nào của Agent Job có nguy cơ vỡ?

## Acceptance

Một câu trả lời dưới `## Answer`: chuyển (kèm ticket task mới) hoặc giữ nguyên (kèm lý do, và cập nhật giai đoạn 5 trong [thiết kế](../../../docs/tool-round-dispatch-redesign.md)). Không sửa code trong ticket này.
