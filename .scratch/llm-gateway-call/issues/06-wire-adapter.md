# 06 — `WireAdapter` cho 4 vendor HTTP

Status: resolved
Type: task
Blocked by: 05

## Bối cảnh

Mục 4 của tài liệu thiết kế. `dispatch_chat_wire` và `dispatch_vision_wire` đều `match lease.vendor` với nhánh `Muse => unreachable!()`; signature của 4 wire lệch nhau; cách phân loại status nằm rải ở `check_wire_status`, `wire_gemini.rs` và `wire_codex.rs::check_codex_response_status`.

## Việc cần làm

1. Tạo `providers/llm/gateway/wire/mod.rs` với `WireCtx`, trait `WireAdapter` và helper phân loại status mặc định (ngữ nghĩa của `check_wire_status`).
2. Chuyển `wire_anthropic`, `wire_codex`, `wire_gemini`, `wire_openai` thành 4 adapter; mỗi adapter trả `AttemptFailure` đã phân loại, kèm `detail` như ticket 05 đã thiết lập.
3. Provider giữ `Arc<dyn WireAdapter>` chọn một lần lúc khởi tạo theo vendor; nếu ticket 07 chưa xong, chọn theo `lease.vendor` qua một hàm `adapter_for(vendor) -> Option<&dyn WireAdapter>`, trả `None` cho Muse thay vì panic.
4. Xoá `dispatch_chat_wire`, `dispatch_vision_wire` và `WireError`.

## Acceptance

- [x] Không còn `unreachable!` trong `providers/llm/gateway/provider/`.
- [x] Test phân loại status cho từng adapter: 401, 403, 408, 429 có và không có `retry-after`, 5xx, 4xx khác, khớp hành vi hiện tại (Gemini 403 không phải `Unauthorized`).
- [x] Toàn bộ `providers/llm/gateway/tests.rs` PASS.

## Comments
- Final integration gates on `feat/llm-gateway-call` at `8b79d3ad`: GatewayCall 13/13, Gateway provider 16/16, Muse 94 passed/1 ignored, endpoint normalization 1/1, persisted DB endpoint 1/1, bootstrap injection 1/1, task-flow executor 3/3, vision integration 1/1; `check`, fmt, clippy, `package vela-server`, and `full` all PASS via `scripts/agent-test.sh`.
