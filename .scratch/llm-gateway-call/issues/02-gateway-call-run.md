# 02 — `GatewayLeases::run` và chuyển chat sang dùng

Status: resolved
Type: task
Blocked by: 01

## Bối cảnh

Mục 3 của tài liệu thiết kế; G1–G6. Đây là bước có đòn bẩy lớn nhất: nó gom giao thức acquire → attempt → refresh → report → failover vào một Module.

## Việc cần làm

1. Thêm `services/llm_gateway/hub/call.rs` với `FailureKind`, `AttemptFailure`, `NoLease`, `GatewayCallError`, `GatewayCallOk<T>` và `LlmGatewayHub::run` theo đúng thuật toán ở mục 3.
2. `GatewayCallError::into_llm_error` giữ đúng bảng map của `WireError::into_llm_error` hiện tại.
3. `provider/chat.rs`: `open_chat_stream_with_config` gọi `hub.run(binding, |lease| …)`; closure gọi `dispatch_chat_wire` và map `WireError` sang `AttemptFailure` (`committed = false`). Nhánh Muse giữ nguyên trong ticket này.
4. `acquire_lease`, `try_refresh_on_unauthorized` và `report_outcome` giữ visibility hiện tại cho tới khi ticket 03 và 04 xong; ticket 05 thu hẹp chúng.

## Acceptance

- [x] Test C1–C12 của ticket 01 PASS.
- [x] Test chat hiện có trong `providers/llm/gateway/tests.rs` PASS không sửa (gồm `llm_gateway_provider_streams_anthropic_and_rotates_on_429_without_retry`, `llm_gateway_gemini_antigravity_streams_tools_vision_and_auto_refreshes_on_401`, `llm_gateway_gemini_403_does_not_mark_upstream_unauthorized_and_pool_fails_over`).
- [x] `provider/chat.rs` không còn vòng `for attempt`.

## Comments
- Final integration gates on `feat/llm-gateway-call` at `8b79d3ad`: GatewayCall 13/13, Gateway provider 16/16, Muse 94 passed/1 ignored, endpoint normalization 1/1, persisted DB endpoint 1/1, bootstrap injection 1/1, task-flow executor 3/3, vision integration 1/1; `check`, fmt, clippy, `package vela-server`, and `full` all PASS via `scripts/agent-test.sh`.
