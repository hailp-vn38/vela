# 03 — Vision dùng Gateway Call

Status: ready-for-agent
Type: task
Blocked by: 02

## Bối cảnh

Mục 1 và mục 10.1 của tài liệu thiết kế. `run_vision` hiện map mọi lỗi lease sang `LlmError::Rejected` và trả `Rejected` khi hết lượt failover.

## Việc cần làm

1. Nhánh HTTP của `provider/vision.rs::run_vision` gọi `hub.run`, closure gọi `dispatch_vision_wire`.
2. Lỗi trả về qua `GatewayCallError::into_llm_error`.
3. Nhánh Muse của vision chuyển ở ticket 04.

## Acceptance

- [ ] Test mới: vision với `pool:v` mà mọi account `429` trả `LlmError::RateLimited`, không phải `Rejected`.
- [ ] Test mới: vision với account cần xác thực lại trả `LlmError::Unauthorized`.
- [ ] Test vision hiện có PASS.
- [ ] `provider/vision.rs` không còn vòng `for attempt` cho HTTP.

## Comments
