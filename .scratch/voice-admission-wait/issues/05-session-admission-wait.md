# 05 — SessionActor dùng Admission Wait cho LLM và TTS

Status: ready-for-agent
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

- [ ] Test S1 ở mức session: TTS hết capacity, capacity nhả sau 200 ms, turn hoàn tất và có audio.
- [ ] Test S2: hết hạn thì turn kết thúc như provider lỗi, không gửi `tts:start`.
- [ ] Test S3: barge-in khi đang chờ thì không có Capacity Refusal và turn mới bắt đầu bình thường.
- [ ] Test S6: segment thứ hai không chờ khi session khác đang chờ.
- [ ] Test S7: `voice_admission_wait_ms = 0` cho đúng hành vi cũ ở cả LLM và TTS.
- [ ] Test tương tự S1/S2 cho LLM.
- [ ] `targeted speech_output vela-server`, `targeted manual_stt vela-server`, `targeted tts_worker_runtime vela-server`, `package vela-server`, `full` PASS.

## Comments
