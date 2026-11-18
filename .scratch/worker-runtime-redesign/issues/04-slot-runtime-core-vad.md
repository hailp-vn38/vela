# 04 — Lõi `SlotRuntime<K>` và chuyển VAD lên lõi

Status: resolved
Type: task
Phase: C
Blocked by: 02, 03

## Bối cảnh

Thiết kế ở mục 3.2 và ADR-0154. VAD đi trước vì có nhiều pha hơn (`Settle` quay lại `Active`) nhưng ít chính sách slot hơn ASR (không có Background, không có cờ `completed`).

## Việc cần làm

1. Tạo `workers/slot/mod.rs` (`pub(in crate::workers)`) với `WorkerKind`, `SlotPhase`, `DeadlinePurpose`, `Transition`, `Observation`, `Termination`, `SlotOptions` và `SlotRuntime<K>`.
2. `SlotRuntime<K>` cài đặt: `new_on_demand`, `new_retained` (dùng pool ticket 03), `open_with(identity, SlotOptions)`, `send`, `register_session`, `unregister_session`, `supervise_pending`, `next_timeout_deadline`, `attach_supervisor`, `shutdown_acknowledged`, `logical_view`, `readiness`, `health_flags`, `work_pending`, `wait_idle`, cùng `try_recv`/`recv_timeout`/`reap_timeouts` ở mức `pub(in crate::workers)`.
3. Thân thread trong `open_with` giữ đúng thứ tự hiện tại: chạy `K::run`, nhả permit của thread, `busy_guard.finish()`, rồi mới phát `Termination::Deferred`; sau đó đặt cờ `completed` nếu có.
4. `Termination::Immediate` chỉ được dùng khi session mở theo nhu cầu; với session giữ sẵn, lõi chuyển nó thành `Deferred` (thay cho `publish_terminal`).
5. Tạo `VadKind` trong `workers/vad/kind.rs`: `transition`, `observe`, `timed_out`, `run` (giữ `VadRechunker` và kiểm tra `end_sample == start_sample + 512`).
6. `VadWorkerRuntime` thành newtype quanh `SlotRuntime<VadKind>`. Interface công khai giữ nguyên. `open_diagnostic` dùng `SlotOptions { permit: None, .. }`; `quarantine_diagnostic` gọi một hàm `quarantine(lease)` của lõi.
7. Unit test của lõi với `FakeKind` (lệnh `Push/Settle/Close`, event `Opened/Settled/Closed/Failed/TimedOut`) phủ I1–I8 mà không cần VAD.

## Lưu ý

- `WorkerKind::run` nhận `&mut Self::Session`; lõi sở hữu việc mở session (pool hoặc `provider.open()`) và phát `K::failed` nếu mở lỗi.
- Không đưa `VadCaptureCycleId` vào lõi; nó nằm trong lệnh và event của `VadKind`.
- Không dùng `dyn WorkerKind`; generic tĩnh là đủ.

## Acceptance

- [ ] `workers/vad/mod.rs` chỉ còn định nghĩa kiểu công khai, newtype và phần riêng của VAD; logic slot nằm trong `workers/slot/`.
- [ ] Test ticket 01 cho VAD PASS, không sửa assertion; test `FakeKind` PASS.
- [ ] `targeted vad vela-server`, `targeted worker_runtime vela-server`, `targeted provider_worker_unload vela-server`, `package vela-server` PASS.
- [ ] Không đổi file ngoài `src/workers/` trừ việc import.

## Comments

### Implementation evidence

- Branch `feat/worker-runtime-redesign-04`, implementation `167213e3`, stabilization follow-up `5c9d8969`; merged to `feat/worker-runtime-redesign` as `8322f540`.
- `targeted vad`, `targeted worker_runtime` (5 tests), `targeted provider_worker_unload` (4 tests), both repaired test cases, `package vela-server` (420s), `check vela-server`, `rustfmt`, and `git diff --check`: PASS.
- Initial package attempt failed at 953 passed / 2 failed / 10 ignored. The fake provider’s second open correctly emitted `Failed`, and the phase test now drains events against its capacity-1 mailbox with a separate settle gate; all affected targeted tests and the package rerun passed.
- Final `scripts/agent-test.sh full`: PASS (612s).
