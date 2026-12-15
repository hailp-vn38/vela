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

- Đo lại thời gian build (touch `crates/llm-gateway/src/wire/openai.rs`, một file wire): `cargo check -p vela-server` 10,05 s (real); `cargo build -p vela-server` 17,42 s (real). `cargo build -p vela-server --timings` PASS trong 103 s, báo cáo ở `~/.cache/ai-agent-voice-target/cargo-timings/cargo-timing.html`. Tài liệu đánh giá ghi check 7–9 s, build ~17 s, nhưng số đó đo khi browser còn trong vela-server nên không so sánh trực tiếp được.
- Lệch khỏi "Cách đo lại": đường dẫn `crates/vela-server/src/browser/mod.rs` không còn (browser đã là crate), `touch` báo lỗi. Đo bằng một file wire trong llm-gateway theo ý ticket ("sửa một file wire"). Mục 6 của tài liệu nên sửa lệnh này (đã ghi trong spec, mục "Tài liệu cần sửa").
- Quyết định: `CallOptions` có thêm `bound_vendor`. Spec ghi facade nhận `GatewayBinding` và `CallOptions`. Trường này giữ kiểm tra vendor đã khóa lúc build (`lease.vendor != bound_vendor`) từ code cũ. Không có nó, một tài khoản bị thay bằng vendor khác giữa lúc kiểm tra và lúc lấy lease sẽ được gọi sang wire của vendor khác.
- Quyết định: `Gateway::new(leases, read_timeout)` dựng HTTP client cho từng provider, giữ read timeout như cũ (`max(first_byte, idle) + 30 s`). `crate::http_client` được dùng chung với `MuseProvider`. Client theo provider giữ connection pool và timeout như trước; client theo từng call sẽ đổi hành vi này.
- Quyết định: merge generation (`effective_generation`), `log_gateway_call_error` và route Muse vẫn ở vela-server. Facade nhận options đã resolve. Spec ghi `CallOptions` "cho phép request ghi đè", phần đó chưa làm ở ticket này và để cho ticket 05/06. Timeout `max_total` của vision vẫn nằm ở `execute_operation`.
- Lệch khỏi "tests.rs chuyển nguyên": chỉ 9 test trong `tests.rs` chuyển sang `crates/llm-gateway/src/wire/tests/` (anthropic 3, openai 1, gemini 2, codex 2, http 1). Các test cần Database, Muse, diagnostic, `LlmGatewayConfig` hoặc API provider (descriptor, diagnostic, muse, factory/late-bound, account binding, rejection busy, clamp của generation override) ở lại `providers/llm/gateway/tests.rs` (1128 dòng). Tên test và phần so sánh giữ nguyên; phần dựng setup đổi sang `WireHarness`.
- Lệch: test inline `mod tests` trong `wire_codex.rs` không được phép theo AGENTS.md. Test `drain_next_sse_line_...` chuyển sang `wire/tests/http.rs`. Test `extract_message_item_text_...` chuyển sang `wire/codex_tests.rs`, khai báo bằng `#[path]` để giữ quyền truy cập hàm private.
- Lệch AGENTS.md về kích thước, chuyển nguyên theo ticket, tách là follow-up: `wire/codex.rs` 720 dòng, `wire/gemini.rs` 690, `wire/anthropic.rs` 409, `wire/tests/gemini.rs` 483. Cả bốn đều vượt 400 dòng.
- G1: không có golden trước khi đổi, vì khi test được viết provider đã đi qua facade. `g1_facade_request_matches_provider_request` so sánh request upstream của đường `GatewayHttpProvider` với đường `Gateway::open_chat` cùng model, binding và tài khoản. So sánh gồm mọi header (đã sắp xếp) và body JSON. Test còn khẳng định `model` và `max_tokens` bằng literal. Vì cả hai đường đều qua facade, test chủ yếu kiểm tra ánh xạ từ `LlmGatewayConfig` sang `CallOptions`.
- Thay đổi ngoài ticket, cần cho G3: `collect_chat_stream` và `responses_input` chuyển xuống `llm-types` (commit 51dd4e3c). Crate wire không được phụ thuộc vela-server.
- Kết quả trước khi format và trước vòng chạy cuối: `package llm-gateway` 57 pass; `targeted wire::tests llm-gateway` 14 pass; `g1_facade_request_matches_provider_request` 1 pass; `package vela-server` PASS (772 s). Sau đó có một vòng chỉ format bằng rustfmt, và chạy lại hai lệnh package trên cây cuối.

### Review llm-gateway-crate (đợt sửa lỗi review)

- **Trùng lặp chat và vision.** `gateway/call.rs` thêm `Gateway::run_wire_call` và trait `WireOp` (`ChatCall`, `VisionCall`). Cả `open_chat_on_binding` và `vision` đi qua một đường: kiểm binding, lease, kiểm vendor của lease, dựng `WireCtx`. Hành vi giữ nguyên: chat dùng `opts.strict_completion`, vision luôn `false`. Test `llm-gateway` 75 pass trước và sau khi đổi.
- **G1 (mở rộng).** `g1_gateway_model_call_sends_the_row_model_and_limits_upstream` (vela-server) gửi cùng một lời gọi qua provider và qua facade trực tiếp, tới một upstream ghi lại path, header và body. Test so sánh endpoint, header (đã sắp xếp) và body, rồi khẳng định `model` và `max_tokens` bằng literal (`CLAUDE`, `512`). Hai đường đều qua facade nên so sánh chủ yếu kiểm ánh xạ từ row sang `CallOptions`.
- **Tách file test.** `gateway_llm_tests.rs` còn dưới 400 dòng; G5 và G6 chuyển sang `gateway_llm_gate_tests.rs`.
- **Còn lại (theo dõi sau):** `wire/codex.rs` (717 dòng), `wire/gemini.rs` (690), `wire/anthropic.rs` (409), `wire/tests/gemini.rs` (483) vẫn vượt 400 dòng như đã ghi ở trên.
