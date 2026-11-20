# 06 — Tách LlmRound

Status: resolved
Type: task
Blocked by: 05

## Bối cảnh
Review mục 3.3.

## Việc cần làm
- Gom `llm_operation`, `pending_llm_start`, `pending_llm_delta`, `llm_finish_pending`, `llm_round` vào một struct có interface hẹp.

## Xong khi
tool_round_executor, llm_runtime tests xanh.

## Comments

- Xong, phạm vi là backlog text. `session/actor/llm_backlog.rs` chứa `LlmTextBacklog`, thay cho `pending_llm_delta` và `llm_finish_pending`.
  - Seam `DeltaSink` có hai adapter: `SpeechSink` trên `SpeechOutput` và một sink giả trong test.
  - Có 4 unit test: đẩy từng scalar UTF-8, chờ capacity, finish chỉ báo một lần, lỗi của sink được trả về.
- Không gom `llm_operation` và `pending_llm_start`: chúng gắn với `LlmRuntime`, admission metrics và turn, nên tách ra không làm interface hẹp hơn.
