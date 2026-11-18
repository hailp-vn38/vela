# 02 — Thu hẹp Interface nhận event của ASR/VAD

Status: resolved
Type: task
Phase: B
Blocked by: 01

## Bối cảnh

`AsrWorkerRuntime::{try_recv, recv_timeout, reap_timeouts}` và các hàm tương ứng của VAD là `pub`. Hai hàm đầu lấy event khỏi ingress chung mà không `dispatch`. Gọi chúng khi `WorkerSupervisor` đang chạy sẽ lấy mất event của Voice Session (xem P2 trong tài liệu thiết kế). Production không gọi chúng.

## Việc cần làm

1. Chuyển `try_recv`, `recv_timeout`, `reap_timeouts` của ASR và VAD thành `pub(in crate::workers)`. `asr/background.rs` vẫn dùng được vì nằm trong `workers`.
2. Ghi doc comment cho `supervise_pending`: đây là driver xác định cho test, an toàn khi chạy song song với `WorkerSupervisor`, và là cách duy nhất để lấy event ngoài supervisor.
3. Sửa các integration test đang gọi ba hàm trên (khoảng `tests/worker_runtime.rs` 14 chỗ, `tests/provider_worker_unload.rs` 8, `tests/vad_segmentation_correctness.rs` 2; kiểm tra lại bằng grep) sang `register_session` + `supervise_pending` + hộp thư, dùng helper từ ticket 01.
4. Unit test trong `src/workers/**` được phép giữ lời gọi nội bộ, nhưng ưu tiên chuyển sang cùng cách.
5. Không đổi TTS (`poll` là Interface của `SpeechOutput` theo ADR-0006).

## Acceptance

- [ ] `grep -rn "\.recv_timeout(\|\.reap_timeouts()\|\.try_recv()" crates/vela-server/tests` không còn lời gọi nào trên ASR/VAD runtime.
- [ ] Các hàm trên không còn trong Interface công khai (`cargo doc` hoặc biên dịch test ngoài crate chứng minh).
- [ ] Test ticket 01 vẫn PASS, không sửa assertion.
- [ ] `targeted worker_runtime`, `targeted provider_worker_unload`, `targeted vad_segmentation` và `package vela-server` PASS.

## Comments

### Evidence (2026-11-18)

Commit `0e1dd457` (merged by `6e3c4f2a`) restricts the ingress-only methods to `pub(in crate::workers)`, documents `supervise_pending`, and migrates integration tests to the shared mailbox harness without changing characterization assertions. The direct runtime-method search in the migrated targets is clean. Follow-up `34b36654` makes cleanup-timeout coverage deterministic with a blocked provider and suppresses intentional dead-code warnings for the internal-only receive methods.

Gates: `targeted worker_runtime vela-server` PASS (18s); `targeted provider_worker_unload vela-server` PASS (3s); `targeted segmenter vela-server` PASS (2 tests, 13s). The requested `targeted vad_segmentation` selector returned PASS but ran 0 tests, so `segmenter` was run to execute the 2 relevant integration tests. `package vela-server` PASS (508s). Final `scripts/agent-test.sh full` PASS (612s).
