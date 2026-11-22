# 07: Responses stateless

Status: ready-for-agent

**What to build:** Client gọi `POST /v1/responses` bằng OpenAI SDK (`client.responses.create`, cả `stream=True`), với `input` là string hoặc mảng item, `instructions`, và function tools. Request có trạng thái bị từ chối rõ ràng.

Xem spec: [`openai_responses`](../spec.md#translator-thuần-appinference_apitranslate).

**Blocked by:** 06

## Chi tiết

- `src/app/inference_api/translate/openai_responses.rs`: `decode`, `Encoder` theo spec. Tham chiếu chiều ngược trong `providers/llm/gateway/wire_codex.rs`:
  - `build_responses_body` `:95-212`;
  - `parse_usage` `:79`;
  - `normalize_tool_parameters` `:62`;
  - tên event `:500-720`.
- Id:
  - `response.id = resp_<uuid simple>`;
  - message item `msg_<uuid>`;
  - function call item `fc_<uuid>`; `call_id` lấy từ `ToolCall.id`.
- `sequence_number` bắt đầu từ 0, tăng 1 mỗi frame.
- Text được gom thành một message item. Item message chỉ mở khi có `TextDelta` đầu tiên và đóng khi gặp `ToolCall` hoặc `Finished`.
- `response.completed.response.output` là danh sách item đầy đủ, theo thứ tự đã phát.
- `status`:
  - `completed` khi kết thúc bình thường;
  - `failed` kèm `error {code, message}` khi lỗi sau byte đầu (C3).
- Handler `src/app/inference_api/responses.rs` dùng chung luồng và helper SSE với ticket 06. Frame SSE có dòng `event: <type>`.

## Acceptance

- [ ] Unit test thứ tự frame tuyệt đối cho bốn kịch bản: chỉ text, chỉ tool call, text rồi tool call, lỗi sau byte đầu.
- [ ] Decode: string input, mảng message (string và `input_text`/`output_text`), `function_call` liền nhau gộp thành một `AssistantToolCalls`, `function_call_output`, `instructions` đứng đầu.
- [ ] `previous_response_id`, `store: true`, tool built-in, `input_image` → 400 với `code` và `param` đúng.
- [ ] Không stream trả object giống `response.completed.response`.
- [ ] HTTP end-to-end với fake provider cho cả hai chế độ; usage theo key ghi đúng một lần.
- [ ] `scripts/agent-test.sh targeted inference_api vela-server` pass.

## Comments
