# 01: `LlmEvent::Usage` và usage cho adapter OpenAI-compatible

**What to build:** Thêm loại event mang token usage vào stream LLM. Adapter OpenAI-compatible đọc usage từ upstream. Mọi consumer hiện có bỏ qua event mới.

**Blocked by:** —

Status: ready-for-agent

Spec: [provider-health-llm-usage](../spec.md)

- [ ] `providers/llm/mod.rs`: thêm `TokenUsage { input_tokens: u64, output_tokens: u64, cached_input_tokens: Option<u64>, reasoning_tokens: Option<u64> }` và `LlmEvent::Usage(TokenUsage)`. Doc comment ghi rõ: phát tối đa một lần, trước `Finished`; vắng mặt nghĩa là không biết, không phải 0.
- [ ] Sửa mọi `match` trên `LlmEvent` để bỏ qua `Usage`: `collect_chat_stream`, voice actor (`session/actor/`), `workers/llm/`, `services/provider/diagnostic/runners.rs` và các chỗ khác. Trình biên dịch sẽ chỉ ra đủ.
- [ ] Adapter OpenAI-compatible (`providers/llm/openai/`): request stream gửi `stream_options: {"include_usage": true}`. Chunk có `usage` sinh `LlmEvent::Usage`: `prompt_tokens` → input, `completion_tokens` → output, `prompt_tokens_details.cached_tokens` → cached, `completion_tokens_details.reasoning_tokens` → reasoning.
- [ ] Server từ chối `stream_options` (400 kèm thông báo field lạ): chưa tự bỏ field trong ticket này. Ghi lại vào Comments nếu gặp trong fixture. Một số server bỏ qua field này, khi đó không phát `Usage`.
- [ ] Test trong `providers/llm/openai/tests.rs`:
  - fixture SSE có chunk usage cuối → đúng một `Usage` trước `Finished`, số khớp;
  - fixture không có usage → không có `Usage`;
  - text và tool call không đổi.
- [ ] `scripts/agent-test.sh targeted llm vela-server` qua.

## Comments
