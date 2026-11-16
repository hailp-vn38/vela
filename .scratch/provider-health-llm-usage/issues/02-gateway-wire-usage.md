# 02: Usage cho các wire của LLM gateway và task flow

**What to build:** Bốn wire của `LlmGatewayProvider` phát `LlmEvent::Usage`. `gateway_executor` điền `ModelResponse.usage`, để projections của task flow có số thật.

**Blocked by:** 01

Status: resolved

Spec: [provider-health-llm-usage](../spec.md)

- [x] `providers/llm/gateway/wire_openai.rs`: gửi `stream_options.include_usage`; đọc prompt/completion và cached/reasoning fields; giữ usage đến trước `Finished`.
- [x] `wire_anthropic.rs`: ghép input/cache từ `message_start` với output từ `message_delta`, phát một event trước `Finished`.
- [x] `wire_gemini.rs`: đọc metadata ở envelope top-level hoặc `response`, giữ chunk cuối có metadata và phát trước `Finished`.
- [x] `wire_codex.rs`: đọc `response.completed.response.usage` cùng cached/reasoning fields.
- [x] Muse wire: doc comment xác nhận Muse agent workflow không cung cấp token counts nên không phát `Usage`.
- [x] `services/task_flow/agent_settings/gateway_executor.rs`: thu `Usage` trong stream, map input/output sang `ModelResponse.usage`; không có thì `None`.
- [x] Test:
  - fixture cho mỗi wire có và không có usage, trong `providers/llm/gateway/tests.rs`;
  - test task flow: `agent_run_finished` có `input_tokens`/`output_tokens` khác 0 khi fake gateway trả usage, trong `services/task_flow/tests.rs`.
- [x] `scripts/agent-test.sh targeted gateway vela-server` và `targeted task_flow vela-server` qua.

## Comments

- Gateway fixtures cover usage and missing usage for all four wire adapters. The OpenAI-compatible request asserts `stream_options.include_usage`; the Anthropic fixture combines `message_start` input/cache with `message_delta` output; Gemini exercises envelope usage metadata; Codex maps the completed response usage. Muse remains unknown because its agent stream does not expose counts.
- The Codex `CustomModelExecutor` integration fixture asserts `ModelResponse.usage`; the task-flow projection fixture asserts `agent_run_finished` retains nonzero counts from the measured `ModelUsage` carried into `RunSummary`.
- Validation: first `scripts/agent-test.sh targeted gateway vela-server` failed after 210s because the second Gemini request omitted fixture-required system/tool fields; the fixture request was corrected. Rerun passed (63s). `scripts/agent-test.sh targeted llm_gateway_ vela-server` passed 16/16; exact `targeted llm_gateway_openai_llm_stream_usage_is_reported_once_and_missing_usage_stays_unknown vela-server` passed 1/1. `targeted task_flow vela-server` passed (9s); exact `targeted task_flow_agent_run_finished_projects_usage_from_a_measured_gateway_response vela-server` passed 1/1. Scoped rustfmt check and `git diff --check` passed.
