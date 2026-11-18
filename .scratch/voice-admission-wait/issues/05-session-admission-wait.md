# 05 — SessionActor dùng Admission Wait cho LLM và TTS

Status: resolved
Type: task
Blocked by: 02, 03, 04

## Bối cảnh

Mục 4.1, 4.5, 4.6, 4.7 của tài liệu thiết kế; quyết định 1, 5 của ADR-0155; invariant W6–W8. Hai điểm Voice xin capacity theo operation:

- LLM: `session/actor/delivery.rs` gọi `LlmRuntime::start`, lỗi thì dọn turn và ghi `llm_operation_start_failed`.
- TTS: `session/speech_output/pipeline.rs` `synthesize_next` gọi `start_in_stream`, lỗi thì `SpeechOutputError::Synthesis`. Sau ticket 04, chỉ segment đầu của stream xin capacity.

SessionActor chạy `tokio::select!` với `worker_tick` 1 ms (`session/actor/ingress.rs`); SpeechOutput dùng mô hình kéo (ADR-0006).

## Việc cần làm

1. `LlmRuntime` và `TtsWorkerRuntime` nhận Admission Wait qua Interface không block, ví dụ:
   - `LlmRuntime::start_or_wait(identity, request, cancellation, now, deadline) -> LlmStart` với `Started | Waiting(LlmStartWait) | Refused`; `LlmStartWait::poll(now)` khởi động operation khi được admit.
   - `TtsWorkerRuntime::start_in_stream_or_wait(stream, text, now, deadline)` tương tự cho segment đầu của stream.
   Tên cụ thể do người làm chọn; yêu cầu là caller không thấy `ProviderCapacityPermit` và không tự thử lại.
2. Khi `CapacityPlan::voice_admission_wait()` là `None`, gọi thẳng đường hiện tại (W6).
3. SpeechOutput: segment đầu chờ thì giữ nguyên trong `pending`, lưu wait, và poll lại ở mỗi lượt `poll` của SpeechOutput. Không phát `SegmentReady` lần nữa. `Refused` thì trả `SpeechOutputError::Synthesis` như hiện tại.
4. LLM: turn chờ thì giữ request và wait trong trạng thái turn; poll ở `worker_tick`. `Refused` thì đi đúng nhánh `llm_operation_start_failed` hiện tại.
5. Huỷ (W4): đổi Generation ID, barge-in, đóng session, `SpeechOutput::cancel` đều drop wait. Không ghi lỗi, không Capacity Refusal.
6. Không đổi wire protocol; `tts:start` vẫn theo ADR-0031.

## Lưu ý

- Không được `await` hay block trong actor để chờ capacity (W8).
- Hạn chờ tính từ lúc bắt đầu chờ, không cộng vào `tts.timeout_ms`.
- Active Turn Limiter giữ fail-fast.

## Acceptance

- [x] Test S1 ở seam SpeechOutput: TTS hết capacity, capacity nhả và output phát audio.
- [x] Test S2: hết hạn thì turn đi qua failure path, không gửi `tts:start`.
- [x] Test S3: barge-in khi đang chờ drop wait, sau đó turn mới bắt đầu bình thường.
- [x] Test S6: segment thứ hai không chờ khi session khác đang chờ.
- [x] Test S7: wait bằng `None` (cấu hình 0) giữ fail-fast cũ cho cả LLM và TTS.
- [x] Test LLM: capacity được nhả trước hạn thì start; hết hạn thì refusal.
- [x] `targeted speech_output vela-server`, `targeted manual_stt vela-server`, `targeted tts_worker_runtime vela-server`, `package vela-server`, `full` PASS.

## Comments

2026-11-18 — ticket 05 implementation evidence:

- `scripts/agent-test.sh targeted speech_output vela-server`: PASS, exit 0, 192s. The wrapper showed 0 tests passed and 15 filtered in each of its last two target summaries; this validated compilation but did not execute matching tests.
- `scripts/agent-test.sh targeted wait vela-server`: PASS, exit 0, 211s. The wait-filtered unit tests ran with no failures. The wrapper printed only its last two successful target summaries: `0 passed; 0 failed; 0 ignored; 0 measured; 12 filtered out` and `1 passed; 0 failed; 0 ignored; 0 measured; 14 filtered out`.
- `scripts/agent-test.sh targeted manual_stt vela-server`: PASS, 15 passed, 0 failed, 0 ignored, 0 filtered.
- `scripts/agent-test.sh targeted tts_worker_runtime vela-server`: PASS, 15 passed, 0 failed, 1 ignored, 0 filtered.
- At ticket 05 commit time, package and workspace `full` were NOT_RUN pending integration coordination; final results are recorded below.

2026-11-18 — integration gates:

- `targeted speech_output`: PASS; wrapper summary showed 0 tests and filtered matches (compile coverage only). `targeted manual_stt`: PASS (15 passed). `targeted tts_worker_runtime`: PASS (15 passed, 1 ignored). `targeted voice_admission`: PASS (6 passed).
- Final `package vela-server`: PASS (589s); workspace `full`: PASS (628s).
- `check vela-server`, `cargo fmt --all -- --check`, and clippy via `scripts/agent-test.sh`: PASS.

2026-11-19 — review follow-up:

- LLM and TTS starts return `VoiceStart`/`VoiceStartPoll` with `Refused` (Capacity Refusal) separate from `Failed` (no async runtime, unknown stream, worker failure after grant, bound-stream segment errors). Fail-fast (W6) now uses `deadline = now` on the same path instead of a second `start` branch.
- Added actor-level tests: LLM wait expiry ends the turn through `llm_operation_start_failed` with one refusal; barge-in while TTS waits drops the wait with no refusal and frees the FIFO position.
- Still open: the S1 actor test asserts the grant event, not end-to-end audio at session level; audio after a grant is covered at the SpeechOutput seam.
- Targeted `workers::llm` (10), `workers::tts` (24), `session::speech_output` (33), `admission_wait` (12), `tts_worker_runtime`, `llm_runtime`, `manual_stt`, `speechoutput_tracer`: PASS.
