# 05 — Chuyển ASR lên lõi slot

Status: resolved
Type: task
Phase: C
Blocked by: 04

## Việc cần làm

1. Tạo `AsrKind` trong `workers/asr/kind.rs`. Ánh xạ: `Finish` → `Arm(Settle)`, `Cancel` → `Arm(Cleanup)`, `Push` khi không `Active` → `Reject`. `Final/Failed/Cancelled` → `Released`. `timed_out(Settle)` → `FinalTimedOut`.
2. `run`: giữ nguyên hành vi hiện tại, kể cả việc `Cancel` **luôn** trả `Termination::Deferred(Cancelled)` ở cả hai chế độ (test ticket 01 khoá điểm này).
3. `AsrWorkerRuntime` thành newtype quanh `SlotRuntime<AsrKind>`; `provider()` và `adapter()` giữ nguyên.
4. `open_background` dùng `SlotOptions { supervised_deadlines: false, completed: Some(..), permit: Some(Background permit) }`. Cơ chế clone với ingress riêng chuyển thành hàm của lõi, ví dụ `SlotRuntime::isolated_ingress(&self) -> Self`, chia sẻ `state` và `admission` nhưng có kênh event riêng không gắn supervisor.
5. `diagnostic(pcm)` giữ nguyên hành vi (pool chung dùng làm `AsrProvider`), chờ ticket 11 quyết định.
6. Xoá các phần trùng lặp còn lại trong `asr/mod.rs`.

## Acceptance

- [ ] `asr/mod.rs` và `vad/mod.rs` không còn hàm slot trùng nhau (`send`, `observe`, `dispatch`, `reap_timeouts`, `supervise_pending`, `shutdown_acknowledged`, `logical_view`...).
- [ ] Test ticket 01 cho ASR PASS, không sửa assertion; `asr/background_tests.rs` PASS.
- [ ] `targeted asr vela-server`, `targeted manual_stt vela-server`, `targeted worker_runtime vela-server`, `package vela-server` PASS; `full` PASS trước khi resolve.
- [ ] Ghi số dòng `src/workers/{asr,vad,slot}` trước và sau vào `## Comments`.

## Comments


- Ticket implementation committed on `feat/worker-runtime-redesign-05` (commit `362302be`): `AsrWorkerRuntime` now delegates to `SlotRuntime<AsrKind>`; ASR slot transitions, retained-session adapter, timeout mapping, provider/adapter accessors, and diagnostics remain behind the existing API. Background streams use `isolated_ingress`, a Background permit, `completed`, and `supervised_deadlines: false`. `Cancel` always returns `Termination::Deferred(Cancelled)`.
- Before/after source line counts (`*.rs` recursively): ASR 1349 -> 1138; VAD 777 -> 773; slot 1237 -> 1287.
- Gates PASS: `targeted worker_runtime_characterization` 10/10 baseline; `targeted asr_background` 6/6; `targeted asr` 222s; `targeted manual_stt` 15/15; `targeted worker_runtime` 5/5; `package vela-server` 665s; `check vela-server` 62s; touched-file rustfmt and `git diff --check`.
- The first full `targeted asr` run exposed the on-demand terminal ordering case (`asr_final_event_does_not_acknowledge_native_exit_or_release_capacity`): Immediate Final was dispatched after the opened session dropped. SlotRuntime now dispatches on-demand Immediate events while the session is still alive; the exact regression test passed 1/1 and the full `targeted asr` rerun passed. Assertions in ticket 01 characterization tests were not changed.
- Workspace formatting was normalized in separate style commit `b15e99fc`; `cargo fmt --all -- --check` PASS. Final `scripts/agent-test.sh full` PASS (612s). The review-fix commit `207b7edd` simplifies the on-demand Immediate path and documents TTS pull-terminal timing; its targeted regression and characterization tests passed.
