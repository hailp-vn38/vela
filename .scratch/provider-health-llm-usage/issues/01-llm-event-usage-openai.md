# 01: `LlmEvent::Usage` và usage cho adapter OpenAI-compatible

**What to build:** Thêm loại event mang token usage vào stream LLM. Adapter OpenAI-compatible đọc usage từ upstream. Mọi consumer hiện có bỏ qua event mới.

**Blocked by:** —

Status: resolved

Spec: [provider-health-llm-usage](../spec.md)

- [x] `providers/llm/mod.rs`: thêm `TokenUsage { input_tokens: u64, output_tokens: u64, cached_input_tokens: Option<u64>, reasoning_tokens: Option<u64> }` và `LlmEvent::Usage(TokenUsage)`. Doc comment ghi rõ: phát tối đa một lần, trước `Finished`; vắng mặt nghĩa là không biết, không phải 0.
- [x] Sửa mọi `match` trên `LlmEvent` để bỏ qua `Usage`: `collect_chat_stream`, voice actor (`session/actor/`), `workers/llm/`, `services/provider/diagnostic/runners.rs` và các chỗ khác. Trình biên dịch sẽ chỉ ra đủ.
- [x] Adapter `openai` (`providers/llm/openai/`): stream Responses API phát `LlmEvent::Usage` từ `response.completed.response.usage`; `input_tokens`/`output_tokens` và detail cached/reasoning được map sang `TokenUsage`. Dùng structured stream để giữ usage cùng dynamic tool calls.
- [x] Không gửi hay tự bỏ `stream_options`: adapter hiện dùng Responses API, endpoint này không nhận field Chat Completions đó. Khi stream không có usage, không phát `Usage`.
- [x] Test trong `providers/llm/openai/tests.rs`:
  - fixture SSE có chunk usage cuối → đúng một `Usage` trước `Finished`, số khớp;
  - fixture không có usage → không có `Usage`;
  - text và tool call không đổi.
- [x] `scripts/agent-test.sh targeted llm vela-server` qua.

## Comments

- Adapter note: this checkout currently routes `openai` chat through the OpenAI Responses API (`/responses`), and the `llm 1.3.8` tool stream discards usage. To retain dynamic tools and usage, the adapter uses the structured stream and maps `response.completed.response.usage`; the stream does not send Chat Completions `stream_options.include_usage` because that field does not apply to this endpoint.
- Validation: `scripts/agent-test.sh targeted llm vela-server` passed (80s). The first run failed to compile the test helper because its Axum router lacked state; fixed with `.with_state`. An earlier pass did not select the added fixtures, so I renamed them to match the selector and separately ran `scripts/agent-test.sh targeted openai_llm_stream vela-server`, which passed both fixtures (2/2, 1s).
