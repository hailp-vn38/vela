# 04: Wire HTTP và facade `Gateway` vào crate

Status: ready-for-agent

**What to build:** Các adapter wire (`anthropic`, `codex`, `gemini`, `openai`/copilot) và phần HTTP của provider gateway chuyển vào `llm_gateway::wire`. Crate có facade `Gateway::{open_chat, vision}` nhận `GatewayBinding` và `CallOptions`. Trong `vela-server`, `GatewayHttpProvider` và `LateBoundGatewayProvider` gọi qua facade này. Hành vi không đổi.

Xem spec: [Wire và `Gateway`](../spec.md#wire-và-gateway). Invariant G1, G3.

**Blocked by:** 01, 03

## Chi tiết

- Chuyển `providers/llm/gateway/{wire/, wire_anthropic.rs, wire_codex.rs, wire_gemini.rs, wire_openai.rs}` và `provider/{chat.rs, vision.rs, wire.rs}`.
- `impl From<GatewayCallError> for LlmError` chuyển vào crate.
- `CallOptions` thay cho việc truyền `LlmGatewayConfig` vào wire (`WireCtx.cfg`). `LlmGatewayConfig` vẫn ở `vela-server` cho tới issue 09, và tự chuyển sang `CallOptions`.
- Ở issue này, facade nhận `GatewayBinding`. Issue 05 thêm `ModelRef`.
- Test wire trong `providers/llm/gateway/tests.rs` (2252 dòng) chuyển vào `crates/llm-gateway/src/wire/tests/`, mỗi vendor một file. Giữ tên test và phần so sánh (G1).
- Thêm test `g1_facade_request_matches_provider_request`: cùng model và binding, request đi qua `Gateway::open_chat` giống hệt request đi qua `GatewayHttpProvider` trước khi đổi.

## Acceptance

- [ ] Các test wire chuyển sang, giữ tên và phần so sánh, và pass.
- [ ] `g1_facade_request_matches_provider_request` pass.
- [ ] `scripts/agent-test.sh package llm-gateway` và `package vela-server` pass.
- [ ] Đo lại thời gian build theo "Cách đo lại" (sửa một file wire, đo `cargo check -p vela-server`), ghi số vào Comments.

## Comments
