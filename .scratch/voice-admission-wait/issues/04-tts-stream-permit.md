# 04 — TTS giữ permit Voice cho cả stream

Status: resolved
Type: task
Blocked by: —

## Bối cảnh

Mục 2 (P2) và 4.5 của tài liệu thiết kế; quyết định 4 của ADR-0155. Làm trước mọi ticket khác và merge riêng.

Hiện tại `start_in_stream` → `start_internal(.., true)` xin một permit Voice cho **mỗi** Speech Segment và lưu nó trong `Slot::_permit`; permit nhả khi `release_terminal` gỡ slot. Trong khi đó worker vẫn bind vào stream (`WorkerRecord::stream`, `StreamRecord::worker`) tới khi `close_stream`. Giữa hai segment, permit đã nhả nhưng worker vẫn bận với stream:

1. Segment 1 của stream A xong, permit nhả.
2. Session B xin permit Voice, được cấp, nhưng không có worker nào `stream.is_none()` nên nhận `TtsWorkerError::Capacity`; permit nhả.
3. Nếu bước 2 đang giữ permit đúng lúc segment 2 của A xin permit, A bị `Capacity`, SpeechOutput trả `Synthesis` và cả Generation bị huỷ.

## Việc cần làm

1. `StreamRecord` có thêm `permit: Option<ProviderCapacityPermit>`.
2. Trong `start_with_permit` với `stream = Some(..)`:
   - Stream chưa có worker: xin permit Voice (như hiện tại), chọn worker, rồi chuyển permit vào `StreamRecord::permit`. Slot không giữ permit.
   - Stream đã có worker: không xin permit; dùng worker của stream như hiện tại.
3. `start_internal` không xin permit cho segment của stream đã có worker. Đường không có stream (`start`, diagnostic, `start_background`) giữ nguyên.
4. Nhả permit đúng lúc worker rời stream:
   - `close_stream` khi không còn slot của stream: drop permit cùng lúc nhả worker.
   - `close_stream` khi slot của stream còn chạy (nhánh `closed_streams`): chuyển permit sang slot đó để nó nhả trong `release_terminal`.
   - Slot của stream bị quarantine: permit theo slot và giữ tới hết process, như quy tắc quarantine hiện tại.
5. Unload/shutdown của TTS runtime vẫn chờ được mọi permit, gồm cả permit đang nằm trong `StreamRecord`.

## Lưu ý

- Không đổi Interface công khai của `TtsWorkerRuntime`.
- `ProviderRuntimeAdmission` không đổi trong ticket này.
- Không động tới SpeechOutput.

## Acceptance

- [x] Test hồi quy tái hiện chuỗi 1–3 ở trên với pool 1 worker, quota 1: segment 2 của A được start thành công. Test này FAIL trên code trước ticket.
- [x] Test: hai segment liên tiếp của một stream dùng đúng một permit (`active_work()` bằng 1 suốt stream, về 0 sau `close_stream`).
- [x] Test: `close_stream` khi segment còn chạy chỉ nhả permit sau khi segment kết thúc.
- [x] `targeted workers::tts vela-server`, `targeted tts_worker_runtime vela-server`, `targeted provider_worker_unload vela-server`, `package vela-server` PASS.
- [x] Chỉ đổi file trong `src/workers/tts/`.

## Comments

- Implemented stream-scoped Voice permit ownership and regression coverage for permit retention across segments, a competing stream, and closing while a segment is active.
- `scripts/agent-test.sh targeted tts_stream vela-server`: PASS (96s; 2 unit tests and 1 associated integration target).
- At ticket 04 commit time, the remaining targeted filters and common gates were NOT_RUN; final results are recorded below.

2026-11-18 — integration gates:

- `targeted tts_stream vela-server`: PASS (2 unit tests and 1 associated integration test). `targeted workers::tts`: PASS (23 passed); `targeted tts_worker_runtime`: PASS (15 passed, 1 ignored); `targeted provider_worker_unload`: PASS (4 passed).
- Final `package vela-server`: PASS (589s); workspace `full`: PASS (628s).
- `check vela-server`, `cargo fmt --all -- --check`, and clippy via `scripts/agent-test.sh`: PASS.
