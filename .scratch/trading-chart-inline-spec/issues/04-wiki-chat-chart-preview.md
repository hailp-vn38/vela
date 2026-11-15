# Có cấp chart_preview cho agent Hỏi wiki không

Type: research
Status: needs-triage
Blocked by: 01, 02

## Question

Agent Hỏi wiki (`crates/vela-server/src/app/admin/knowledge/ask.rs`) chỉ đọc. Sau ticket 01, `chart_preview` là tool `ReadOnly`, và sau ticket 02 câu trả lời chat hiển thị được fence `trading-chart`. Có nên cấp tool và skill này cho agent đó không?

Cần trả lời:

- Agent Hỏi wiki nhận tool và skill qua đâu, và thêm một tool có đụng tới giới hạn round hay budget của nó không.
- Câu trả lời có fence spec có được lưu trong lịch sử hội thoại không, và điều đó có chấp nhận được với yêu cầu "không lưu dữ liệu chart" không.
- Chi phí token của skill trong prompt Hỏi wiki.

Chưa ai đọc `ask.rs` cho câu hỏi này; thiết kế chỉ khẳng định là tool không còn cản về mặt quyền ghi.
