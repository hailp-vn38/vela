# 03: GenerationOverrides trong LlmRequest

Status: ready-for-agent

**What to build:** Cho caller chỉnh `max_tokens`, `temperature` và `reasoning_effort` theo từng request. Override được gộp với config của Pool Model đúng một lần trong provider, luôn bị kẹp theo giới hạn của Pool Model (C6). Không override thì hành vi y như hiện tại.

Xem spec: [Refactor hỗ trợ](../spec.md#refactor-hỗ-trợ), invariant C6, ADR 0160 mục 7.

**Blocked by:** —

## Chi tiết

- `crates/vela-server/src/providers/llm/mod.rs:303`: thêm vào `LlmRequest`:
  ```rust
  pub generation: Option<GenerationOverrides>,
  #[derive(Clone, Debug, Default, PartialEq)]
  pub struct GenerationOverrides {
      pub max_tokens: Option<u32>,
      pub temperature_percent: Option<u16>,
      pub reasoning_effort: Option<String>,
  }
  ```
  Cập nhật `text_turn`, `From<String>`, `From<&str>` và mọi chỗ dựng `LlmRequest` bằng struct literal (`grep -rn "LlmRequest {"`), truyền `generation: None`.
- Hàm thuần `effective_generation(cfg_max, cfg_context_limit, cfg_temp, cfg_effort, overrides) -> (max_tokens, temperature_percent, reasoning_effort)`, đặt cạnh `valid_generation_bounds` (`mod.rs:195`):
  - `max_tokens` của override bị kẹp `min(override, cfg.max_tokens nếu có, context_limit nếu có)` và tối thiểu 1.
  - `temperature_percent` bị kẹp 0–200.
  - `reasoning_effort` chỉ nhận giá trị mà adapter chấp nhận (dùng lại validation hiện có của config); giá trị lạ thì bỏ qua override, giữ config.
- `GatewayHttpProvider` (`providers/llm/gateway/provider/chat.rs`): trước khi tạo `WireCtx`, clone `LlmGatewayConfig` thành config hiệu lực nếu `request.generation` có giá trị. Bốn file wire không đổi.
- `ConfiguredOpenAiLlm` (`providers/llm/openai/chat.rs`, `provider.rs:95-112`): áp cùng hàm khi dựng body.
- `MuseProvider` và các provider khác bỏ qua `generation`.

## Acceptance

- [ ] Unit test `effective_generation`: không override, override nhỏ hơn giới hạn, lớn hơn giới hạn, Pool Model không có giới hạn, temperature ngoài khoảng, effort lạ.
- [ ] Test gateway với fake HTTP upstream: body gửi đi có `max_tokens`/`temperature` theo override đã kẹp; không override thì body giống hệt trước.
- [ ] Test tương tự cho provider OpenAI API-key.
- [ ] `scripts/agent-test.sh targeted providers::llm vela-server`, `targeted llm_gateway vela-server`, `targeted providers::llm::gateway vela-server` pass; `package vela-server` build sạch.

## Comments
