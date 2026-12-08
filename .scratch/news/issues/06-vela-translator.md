# 06 — `Llm` của vela bọc `ModelGateway`

Status: ready-for-agent
Type: task
Blocked by: 02

Cài đặt port `Llm` trong vela-server bằng `ModelGateway` (giống orchestrator): dựng `ModelRequest` từ `system`/`user`, trả text. Prompt, chia lô và đọc JSON nằm trong crate `news`, không ở đây. Không có provider thì `Ports { llm: None }`.
