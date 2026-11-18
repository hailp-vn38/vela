# 03 — `RetainedPool<S>` dùng chung cho ASR và VAD

Status: resolved
Type: task
Phase: C
Blocked by: 01

## Bối cảnh

`workers/asr/pool.rs` và `workers/vad/pool.rs` lặp lại `initialize`, `take`, `shutdown`, `readiness`, `health_flag` và wrapper `RetainedSession` với cờ `reusable`/`reset` cùng `Drop` trả session về pool hoặc đánh dấu unhealthy. Thiết kế ở mục 3.3.

## Việc cần làm

1. Tạo `workers/slot/pool.rs` (hoặc `workers/retained.rs` nếu ticket 04 chưa tạo thư mục `slot/`) với `ResettableSession`, `RetainedPool<S: ?Sized>`, `Retained<S>`.
2. `initialize(count, open, warmup)` đo `NativeReadiness.initialization` quanh `open` và `warmup` quanh `warmup` + `reset`, đúng như code hiện tại.
3. `Retained<S>` cung cấp helper `track<T, E>(&mut self, result: Result<T, E>) -> Result<T, E>` để cập nhật `reusable` và cờ healthy. `Drop` dùng chung; log `*_session_pool_degraded` lấy subsystem/event từ tham số của pool.
4. Cài `AsrSession for Retained<dyn AsrSession>` và `VadSession for Retained<dyn VadSession>`, giữ nguyên thứ tự hiện tại: `finish`/`close` gọi `reset` sau khi thành công; `push` đặt `reset = false`; ASR `cancel` đặt `reset = false`.
5. Giữ `impl AsrProvider for Arc<RetainedPool<dyn AsrSession>>` cho ASR diagnostic (ticket 11 sẽ xem lại).
6. Xoá `asr/pool.rs` và `vad/pool.rs`; chuyển test `reset_failure_marks_retained_pool_unhealthy_without_replacement` sang pool chung và thêm bản cho VAD.

## Acceptance

- [ ] Hai file pool cũ bị xoá; `AsrWorkerRuntime`/`VadWorkerRuntime` dùng pool chung.
- [ ] Kiểm tra warmup của từng kind không đổi (VAD: khoảng 0..512, xác suất hữu hạn trong [0, 1]; ASR: text ≤ 32 768 byte).
- [ ] Test ticket 01 PASS; `targeted pool vela-server` và `package vela-server` PASS.
- [ ] `readiness()` của runtime cho kết quả cùng thành phần như trước (kiểm tra bằng `bin/provider-runtime-bench` hoặc test).

## Comments

### Evidence (2026-11-18)

Commit `789d6b05` (merged by `34ced42f`) adds `workers/retained.rs`, adapts ASR/VAD sessions, removes `asr/pool.rs` and `vad/pool.rs`, preserves per-kind warmup validation/readiness timing, and adds retained reset-failure tests for both kinds. Test-local ASR uses a ≤32 KiB output; VAD checks samples 0..512 and finite probability in [0, 1].

Gates: `targeted pool vela-server` PASS (294s); `package vela-server` PASS (526s, 955 library tests plus integration targets). The package build reported `next_asr` as dead code in the shared harness; follow-up `7cbd773a` annotates target-specific helpers. Readiness timing was verified by `targeted readiness_separates_session_open_from_warmup_and_reset vela-server` PASS (1 test, 114s; commit `f9ee6eb1`). An unrelated linker warning was also reported. Final `scripts/agent-test.sh full` PASS (612s).
