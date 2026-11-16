# 02: Usage cho các wire của LLM gateway và task flow

**What to build:** Bốn wire của `LlmGatewayProvider` phát `LlmEvent::Usage`. `gateway_executor` điền `ModelResponse.usage`, để projections của task flow có số thật.

**Blocked by:** 01

Status: ready-for-agent

Spec: [provider-health-llm-usage](../spec.md)

- [ ] `providers/llm/gateway/wire_openai.rs`: gửi `stream_options.include_usage`, đọc `usage` như ticket 01. Dùng chung hàm map nếu được.
- [ ] `wire_anthropic.rs`: input từ `message_start.message.usage.input_tokens`; cached từ `cache_read_input_tokens`; output từ `message_delta.usage.output_tokens`, lấy giá trị cuối. Phát `Usage` trước `Finished`.
- [ ] `wire_gemini.rs`: `usageMetadata.promptTokenCount` → input, `candidatesTokenCount` → output, `cachedContentTokenCount` → cached, `thoughtsTokenCount` → reasoning. Lấy chunk cuối có metadata.
- [ ] `wire_codex.rs`: `response.completed.response.usage.{input_tokens, output_tokens, input_tokens_details.cached_tokens, output_tokens_details.reasoning_tokens}`.
- [ ] Muse wire: nếu upstream không có usage thì không phát. Ghi rõ trong doc comment.
- [ ] `services/task_flow/agent_settings/gateway_executor.rs:344`: thu `Usage` trong vòng đọc stream, map sang `ModelResponse.usage` của orchestrator-agent. Không có thì để `None` như cũ.
- [ ] Test:
  - fixture cho mỗi wire có và không có usage, trong `providers/llm/gateway/tests.rs`;
  - test task flow: `agent_run_finished` có `input_tokens`/`output_tokens` khác 0 khi fake gateway trả usage, trong `services/task_flow/tests.rs`.
- [ ] `scripts/agent-test.sh targeted gateway vela-server` và `targeted task_flow vela-server` qua.

## Comments
