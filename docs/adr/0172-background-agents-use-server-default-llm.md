# ADR 0172 — Agent nền dùng LLM mặc định của server

Status: Chấp nhận, đã triển khai, 2026-12-22.
Bổ sung [ADR 0171](0171-web-managed-models-and-providers.md): LLM của agent nền không còn nằm trong file config.

## Context

`[orchestrator]` có `endpoint`, `api_key`, `model` riêng, tạo ra provider `orchestrator:default`. Agent nào chưa chọn LLM trên web, hoặc chọn một LLM đã mất, thì chạy bằng provider này. Đổi nó phải sửa file và restart, trong khi mọi provider khác đã nằm trong DB và có sẵn LLM mặc định của server.

## Decision

1. Bỏ ba khóa khỏi `[orchestrator]`. File còn khóa nào thì server báo lỗi và dừng.
2. Thứ tự chọn LLM: LLM riêng của agent, LLM chung cho Orchestrator hoặc Worker, rồi LLM mặc định của server. Ref đã mất hoặc không dùng được cho agent đó thì dùng thẳng mặc định của server. Ref `orchestrator:default` đã lưu được coi là ref đã mất.
3. API settings trả `null` khi theo mặc định và trả ref mặc định ở `default_llm_provider`. Khi lưu, chuỗi rỗng là quay về mặc định; `null` hoặc vắng mặt là giữ nguyên.
4. Đổi hoặc xóa LLM mặc định cập nhật agent đang chạy ngay.
5. Server chưa có mặc định có tag `chat` thì vẫn khởi động. Lượt chạy của agent chưa có LLM báo `MODEL_NOT_CONFIGURED`, không tự chọn một LLM khác.
6. Giữ `context_limit_tokens`, `max_output_tokens`, `request_timeout_ms`: chúng dùng khi LLM không khai báo giới hạn. `context_limit_tokens` còn là ngân sách context của runtime và của tool Wiki.

## Consequences

- Nâng cấp: xóa ba khóa khỏi config, rồi đặt LLM mặc định trên web nếu chưa có.
- Run bị gián đoạn trước khi đổi LLM thì không tự chạy tiếp, vì orchestrator chặn resume khi route thay đổi.
