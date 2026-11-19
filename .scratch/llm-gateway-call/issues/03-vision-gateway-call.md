# 03 — Vision dùng Gateway Call

Status: resolved
Type: task
Blocked by: 02

## Bối cảnh

Mục 1 và mục 10.1 của tài liệu thiết kế. `run_vision` hiện map mọi lỗi lease sang `LlmError::Rejected` và trả `Rejected` khi hết lượt failover.

## Việc cần làm

1. Nhánh HTTP của `provider/vision.rs::run_vision` gọi `hub.run`, closure gọi `dispatch_vision_wire`.
2. Lỗi trả về qua `GatewayCallError::into_llm_error`.
3. Nhánh Muse của vision chuyển ở ticket 04.

## Acceptance

- [x] Test mới: vision với `pool:v` mà mọi account `429` trả `LlmError::RateLimited`, không phải `Rejected`.
- [x] Test mới: vision với account cần xác thực lại trả `LlmError::Unauthorized`.
- [x] Test vision hiện có PASS.
- [x] `provider/vision.rs` không còn vòng `for attempt` cho HTTP.

## Comments
- Final integration gates on `feat/llm-gateway-call` at `8b79d3ad`: GatewayCall 13/13, Gateway provider 16/16, Muse 94 passed/1 ignored, endpoint normalization 1/1, persisted DB endpoint 1/1, bootstrap injection 1/1, task-flow executor 3/3, vision integration 1/1; `check`, fmt, clippy, `package vela-server`, and `full` all PASS via `scripts/agent-test.sh`.
