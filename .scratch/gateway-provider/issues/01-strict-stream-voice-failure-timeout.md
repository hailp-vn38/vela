# 01: Stream bị cắt là lỗi; Voice biết lý do lỗi và có trần timeout

Status: resolved
Spec: ../spec.md (user stories 1–3, 5–8, 34; story 4 ngoài phạm vi)
Thiết kế: docs/adr/0185-llm-gateway-limits-and-usage.md, bước 9, 10 (phần Voice), 11

Gộp ba bước vì cùng đụng `run_operation`, `LlmFailureReason` và `workers/llm/tests.rs`: một vòng build `llm-gateway` + `vela-server`.

## Mục tiêu

Một stream của `gateway:<ref>` chỉ thành công khi upstream báo xong. Voice kết thúc turn bằng lỗi có phân loại, và không chờ quá trần của Voice.

## Phạm vi

**Bước 9: strict completion.**
- Kiểm tra trước: provider khác qua `LlmRuntime` (`openai`, `opencode_free`, bridge crate `llm` trong `providers/llm/mod.rs`) có luôn phát `Finished` không. Sửa provider nào kết thúc bằng `None` khi thành công.
- `GatewayLlmProvider::stream` dùng `strict_completion: true`, bọc stream bằng adapter phát `Err(LlmError::Transient)` khi kết thúc mà chưa có `Finished`, và ghi log `gateway_stream_truncated` kèm chi tiết lỗi từ sink của wire. Dùng `Transient`, không dùng `Failed`: `metered::classify` map `Failed` → `Unreachable` (xem spec).
- `run_operation`: `None` → `Failed { Truncated }` (đường phòng thủ cho provider khác). Turn đi đường lỗi hiện có (`on_llm_event` → `fail_speech_delivery()` trong `session/actor/delivery.rs`), không lưu thành Delivered Assistant Response.
- `LlmDiagnosticOperation`: `None` là lỗi.
- `app/inference_api/respond.rs`:
  - Stream: `None` chưa thấy `Finished` → `encoder.fail(upstream_error)`; `None` ở event đầu tiên → HTTP `502 upstream_error`.
  - Không stream (`!streaming`): `None` chưa thấy `Finished` → HTTP `502 upstream_error` thay vì JSON hoàn chỉnh.

**Bước 11: lý do lỗi.**
- `LlmFailureReason` thêm `RateLimited`, `Unauthorized`, `Rejected`, `Transient`, `Truncated` (giữ `Copy`). Map `LlmError` khi mở stream và khi đang stream theo bảng trong spec (`Failed`/`ToolOutcomeUnknown` → `OpenStream`/`Stream` theo phase; `Timeout` → `TimedOut`). Log `llm_stream_failed` ghi đúng reason và `phase`.
- Chỉ log/telemetry. Không chọn câu báo lỗi cho người dùng: session actor chưa có cơ chế đó (user story 4 ngoài phạm vi). Log `llm_operation_ended_without_deliverable` trong `on_llm_event` đã ghi `reason`, không cần sửa.

**Bước 10, phần Voice: timeout theo row có trần.**
- `LlmRuntime` giữ `RequestLimits` thay `Duration`; provider khác: `first_byte = idle = max_total = timeout_ms`.
- `materialize_gateway_model`: `first_byte`/`idle` = min(row, trần `TimeoutProfile::Interactive`), `max_total` = min(row, `config.timeout_ms`, 60 s).
- `run_operation` áp ba giới hạn; chỉ `TextDelta`/`ToolCall` tính là hoạt động (`Activity` không). Hết giới hạn → `Failed { TimedOut }`.
- `first_byte` và `max_total` tính từ trước `provider.stream()` (gồm lấy lease, refresh, failover lúc mở stream).
- Một watchdog (ADR 0132): bỏ `tokio::time::timeout(timeout, run_operation(..))` trong `start_with_permit`, ba giới hạn nằm trong `run_operation`. Log timeout giữ event `llm_stream_failed` với reason `timed_out`.
- `LlmRuntime::invoke` dùng `max_total` thay cho `self.timeout`.
- Các constructor nhận `Duration` (`new`, `new_with_voice_reservation`, `new_with_admission`) giữ chữ ký và tự đổi thành `RequestLimits` đều. Chỗ gọi ngoài test: `LlmRuntime::new` ở `app/state.rs`, `app/admin/knowledge/ask.rs`, `session/admission/profile.rs`, `session/actor/construct.rs`; `new_with_admission` ở `providers/gateway_model.rs` (`materialize_gateway_model`) và `providers/database_loader.rs` (provider LLM trong DB). Chỉ `materialize_gateway_model` truyền limits riêng: thêm một constructor nhận `RequestLimits` cùng admission, không sửa mọi chỗ gọi.
- Phần watchdog của Inference API thuộc ticket 02.

## Test

- `llm-gateway`: fixture SSE bị cắt — anthropic thiếu `message_stop`, gemini thiếu `finish_reason` và có payload `error` giữa stream, codex `response.incomplete`. Strict thì không có `Finished`.
- `vela-server`:
  - `GatewayLlmProvider::stream` trên upstream bị cắt trả `Err(LlmError::Transient)` ở cuối.
  - `workers/llm/tests.rs`: `None` → `Truncated`; mỗi `LlmError` → đúng reason theo bảng của spec, ở cả lúc mở và lúc đang stream; không byte nào → fail sau `first_byte`; chỉ `Activity` → fail sau `first_byte`; dừng giữa chừng → fail sau `idle`; delta đều → không bị cắt trước `max_total`. Dùng thời gian tokio giả lập.
  - `LlmDiagnosticOperation` với `None` trả lỗi.
  - `/v1` stream bị cắt gửi frame lỗi rồi `[DONE]`; stream rỗng trả `502`; request không stream bị cắt trả `502`.
  - Turn Voice bị cắt giữa câu: lịch sử (`record_transcript`/`dialogue_history`) không có câu cụt.
  - `gateway_model_tests.rs`: row Standard → Voice 30/30/60 s; row `first_byte_ms = 10_000` → 10 s.

```bash
scripts/agent-test.sh targeted strict llm-gateway
scripts/agent-test.sh targeted gateway_llm vela-server
scripts/agent-test.sh targeted workers::llm vela-server
scripts/agent-test.sh targeted gateway_model vela-server
scripts/agent-test.sh targeted inference_api vela-server
scripts/agent-test.sh targeted session::actor vela-server
scripts/agent-test.sh check
```

## Tiêu chí xong

- [ ] Upstream đóng stream giữa câu trả lời: Voice kết thúc turn bằng lỗi (`transient` ở log Voice, `gateway_stream_truncated` ở log adapter), lịch sử không có câu cụt; `/v1` stream nhận frame lỗi thay vì `finish_reason: stop`; `/v1` không stream nhận `502`.
- [ ] Upstream không trả token: Voice báo lỗi sau 30 s. Không row nào làm Voice chờ quá 60 s.
- [ ] Log `llm_stream_failed` phân biệt `rate_limited`, `unauthorized`, `rejected`, `transient`, `truncated`, `timed_out`, `open_stream`, `stream`.
- [ ] Provider LLM ngoài gateway vẫn pass test hiện có.

## Comments

- Kiểm tra provider khác (trước khi coi `None` là lỗi): bridge crate `llm` phát `Finished` khi gặp `StreamChunk::Done` (`providers/llm/mod.rs`, `[DONE]` hoặc `finish_reason`); `stream_openai_request` (dùng bởi `openai` chat và `opencode_free`) phát `Finished` khi stream của bridge kết thúc sau khi đã có text hoặc tool call, và `Rejected` khi rỗng; `openai/responses.rs` phát `Finished` khi gặp `response.completed`. Không provider nào thành công mà kết thúc bằng `None`, nên không cần sửa.
