# 06: Chat Completions qua InferenceStream

Status: ready-for-agent

**What to build:** Client gọi `POST /v1/chat/completions` bằng OpenAI SDK, cả stream và không stream, có tool calls, và nhận kết quả từ Pool Model qua Gateway Call. Lease được giữ suốt stream (C1), usage theo key được ghi đúng một lần (C2), lỗi theo C3.

Xem spec: [Deep module](../spec.md#deep-module-servicesinference_api), [Translator thuần](../spec.md#translator-thuần-appinference_apitranslate), [Lớp HTTP](../spec.md#lớp-http-appinference_api).

**Blocked by:** 01, 02, 03, 05

## Chi tiết

**`InferenceApi::run` và `InferenceStream`** (`src/services/inference_api/{invoke.rs, stream.rs, usage.rs}`)
- `run`:
  - gọi `desired_provider_by_key` (ticket 01) với `provider_key` của `ApiModel`;
  - gọi `provider_runtime_manager.acquire_until(snapshot, deadline)`, với deadline theo `admission_deadline()` của manager;
  - lấy provider bằng `lease.runtimes()?.llm(key)?.provider()`;
  - đặt `req.usage_source = UsageSource::InferenceApi`, rồi gọi `provider.stream(req)`.
  - Tham chiếu cách giữ holder: `src/app/admin/knowledge/ask.rs:239-268`.
- Map lỗi sang `InferenceError` theo bảng trong spec:
  - lỗi admission/runtime chưa sẵn sàng → `Unavailable`;
  - `LlmError::Rejected` → `Unavailable`;
  - rate limit → `RateLimited`;
  - còn lại → `Upstream`.
- `InferenceStream` bọc `LlmEventStream`:
  - giữ lease holder;
  - ghi nhận `Usage`, có lỗi hay không, đã kết thúc hay chưa;
  - ghi một entry vào ledger theo key (ticket 02, sink mới ghi `inference_api_usage_hourly`) khi gặp `Finished`, lỗi, hoặc trong `Drop` nếu chưa ghi.
  - Thiếu `Usage` thì `unknown_usage = 1`, không ghi 0 token.
- Ledger theo key flush định kỳ và khi shutdown, đăng ký cùng chỗ với `usage_ledger` hiện có trong `AppState`.

**Translator `src/app/inference_api/translate/openai_chat.rs`**
- `decode` và `Encoder` đúng như spec.
- `id = chatcmpl-<uuid simple>`, `created` = unix giây lúc nhận request, `model` = model id client gửi.

**Handler `src/app/inference_api/chat.rs`**
- Luồng: `decode` → `resolve` → `run`.
- `stream: true`: dùng `axum::response::sse::Sse` với keep-alive 15 giây (`sse.rs`), pipe `InferenceStream` qua `Encoder`. Lỗi giữa stream thì gọi `Encoder::fail`, phát chunk lỗi `{"error":{...}}` rồi `[DONE]`.
- `stream: false`: fold toàn bộ stream qua cùng `Encoder`, rồi trả `into_object()`.
- Client ngắt kết nối thì axum drop stream; không cần xử lý thêm ngoài `Drop` của `InferenceStream`.

## Acceptance

- [ ] Unit test translator: mọi role và dạng content, tool_choice, `n>1`, `image_url` → 400; chuỗi `LlmEvent` mẫu ra đúng chuỗi chunk và `[DONE]`; `include_usage`; stream và không stream cho cùng nội dung.
- [ ] Test `InferenceStream` với fake provider: C1 (drop giữa chừng thì holder được thả, kiểm qua runtime metrics hoặc fake lease), C2 (đúng một entry cho thành công, lỗi, drop).
- [ ] HTTP: chat không stream trả `chat.completion` đúng dạng; stream parse được bằng một parser SSE tối giản trong test; tool call round-trip (assistant tool_calls rồi tool message) chạy được.
- [ ] C3: fake provider lỗi trước event đầu thì nhận status 429/503/502 theo loại; lỗi sau event đầu thì status 200 và có chunk lỗi.
- [ ] `inference_api_usage_hourly` có row đúng `api_key_id`, `model_id` sau request; `llm_usage_hourly` có source `inference_api`.
- [ ] `scripts/agent-test.sh targeted inference_api vela-server` pass; `package vela-server` pass.

## Comments
