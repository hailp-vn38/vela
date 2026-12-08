# 06 — `Llm` của vela bọc `ModelGateway`

Status: resolved
Type: task
Blocked by: 02

Cài đặt port `Llm` trong vela-server bằng `ModelGateway` (giống orchestrator): dựng `ModelRequest` từ `system`/`user`, trả text. Prompt, chia lô và đọc JSON nằm trong crate `news`, không ở đây. Không có provider thì `Ports { llm: None }`.

Xong khi: test với gateway giả có sẵn (`model_gateway/test_gateway.rs`): `system`/`user` vào đúng `ModelRequest`, text trả về nguyên vẹn, lỗi gateway thành `LlmError`.

## Comments

- Hoàn tất qua `NewsLlm`, ánh xạ `system`/`user` vào `ModelRequest`, trả nguyên văn text và chuyển lỗi gateway thành `LlmError`. Gate `scripts/agent-test.sh targeted news_llm vela-server`: PASS (2/2); format và `git diff --check` PASS. Commit ticket: `a5c6ed6c`.
