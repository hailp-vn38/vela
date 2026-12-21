# 01: Stream bị cắt là lỗi; Voice biết lý do lỗi và có trần timeout

Status: ready-for-agent
Spec: ../spec.md (user stories 1–8, 34)
Thiết kế: docs/gateway-provider-implementation.md, bước 9, 10 (phần Voice), 11

Gộp ba bước vì cùng đụng `run_operation`, `LlmFailureReason` và `workers/llm/tests.rs`: một vòng build `llm-gateway` + `vela-server`.

## Mục tiêu

Một stream của `gateway:<ref>` chỉ thành công khi upstream báo xong. Voice kết thúc turn bằng lỗi có phân loại, và không chờ quá trần của Voice.

## Phạm vi

**Bước 9: strict completion.**
- Kiểm tra trước: provider khác qua `LlmRuntime` (`openai`, `opencode_free`, bridge crate `llm` trong `providers/llm/mod.rs`) có luôn phát `Finished` không. Sửa provider nào kết thúc bằng `None` khi thành công.
- `GatewayLlmProvider::stream` dùng `strict_completion: true`, bọc stream bằng adapter phát `Err(LlmError::Failed)` khi kết thúc mà chưa có `Finished` (log chi tiết lỗi từ sink của wire).
- `run_operation`: `None` → `Failed { Truncated }`. Turn đi qua `terminalize_llm_failure`, không lưu thành Delivered Assistant Response.
- `LlmDiagnosticOperation`: `None` là lỗi.
- `app/inference_api/respond.rs`: `None` chưa thấy `Finished` → `encoder.fail(upstream_error)`; `None` ở event đầu tiên → HTTP `502 upstream_error`.

**Bước 11: lý do lỗi.**
- `LlmFailureReason` thêm `RateLimited`, `Unauthorized`, `Rejected`, `Transient`, `Truncated` (giữ `Copy`). Map `LlmError` khi mở stream và khi đang stream. Log `llm_stream_failed` ghi đúng reason.
- `terminalize_llm_failure` chọn thông điệp theo reason nếu delivery đã có chỗ; nếu chưa, chỉ log/telemetry (ghi lại lựa chọn trong Comments).

**Bước 10, phần Voice: timeout theo row có trần.**
- `LlmRuntime` giữ `RequestLimits` thay `Duration`; provider khác: `first_byte = idle = max_total = timeout_ms`.
- `materialize_gateway_model`: `first_byte`/`idle` = min(row, trần `TimeoutProfile::Interactive`), `max_total` = min(row, `config.timeout_ms`).
- `run_operation` áp ba giới hạn; chỉ `TextDelta`/`ToolCall` tính là hoạt động (`Activity` không). Hết giới hạn → `Failed { TimedOut }`.
- Phần watchdog của Inference API thuộc ticket 02.

## Test

- `llm-gateway`: fixture SSE bị cắt — anthropic thiếu `message_stop`, gemini thiếu `finish_reason` và có payload `error` giữa stream, codex `response.incomplete`. Strict thì không có `Finished`.
- `vela-server`:
  - `GatewayLlmProvider::stream` trên upstream bị cắt trả `Err` ở cuối.
  - `workers/llm/tests.rs`: `None` → `Truncated`; mỗi `LlmError` → đúng reason; không byte nào → fail sau `first_byte`; chỉ `Activity` → fail sau `first_byte`; dừng giữa chừng → fail sau `idle`; delta đều → không bị cắt trước `max_total`. Dùng thời gian tokio giả lập.
  - `LlmDiagnosticOperation` với `None` trả lỗi.
  - `/v1` stream bị cắt gửi frame lỗi rồi `[DONE]`; stream rỗng trả `502`.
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

- [ ] Upstream đóng stream giữa câu trả lời: Voice kết thúc turn bằng lỗi `truncated`, lịch sử không có câu cụt; `/v1` stream nhận frame lỗi thay vì `finish_reason: stop`.
- [ ] Upstream không trả token: Voice báo lỗi sau 30 s. Không row nào làm Voice chờ quá 60 s.
- [ ] Log `llm_stream_failed` phân biệt `rate_limited`, `unauthorized`, `rejected`, `transient`, `truncated`, `timed_out`.
- [ ] Provider LLM ngoài gateway vẫn pass test hiện có.

## Comments
