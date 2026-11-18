# 01 — Test đặc tả hành vi ASR/VAD trước khi refactor

Status: resolved
Type: task
Phase: A
Blocked by: —

## Bối cảnh

Ticket 04 và 05 thay toàn bộ phần thân của `workers/asr/mod.rs` và `workers/vad/mod.rs`. Trước đó cần khoá hành vi hiện tại bằng test đi qua Interface, bao gồm cả các điểm ASR và VAD đang **khác nhau**, để việc gộp không vô tình "chuẩn hoá" chúng.

## Việc cần làm

1. Rà các test hiện có (`tests/worker_runtime.rs`, `tests/worker_runtime_review.rs`, `tests/provider_worker_unload.rs`, `tests/vad_segmentation_correctness.rs`, `src/workers/vad/tests.rs`, `src/workers/asr/background_tests.rs`, test trong `asr/pool.rs`). Lập bảng invariant đã có test và invariant còn thiếu, ghi vào `## Comments`.
2. Viết test bổ sung cho các ô còn trống của ma trận sau, cho cả hai chế độ On-demand (`new`) và Retained (`try_new`) khi chế độ đó có ý nghĩa:

| Invariant / hành vi | ASR | VAD |
|---|---|---|
| I1 slot được giải phóng khi có event Released | `Final`, `Failed`, `Cancelled` | `Closed`, `Failed` |
| I1 slot quarantine không bị xoá khi event Released tới muộn | có | có |
| I2 `shutdown_acknowledged() == false` khi còn slot quarantine | có | có |
| I3 `Cancel`/`Close` ngay sau đó `open` không trả `Capacity` (Retained, `max_workers = 1`) | có | có |
| I4 event kết thúc của session đã `unregister_session` vẫn giải phóng slot | có | có |
| I5 hộp thư đầy không chặn `supervise_pending` | có | có |
| I6 `Push` sau `Finish`/`Reset`/`Close` trả `UnknownLease` | có | có |
| I6 `QueueFull` không đổi pha | có | có |
| I7 slot Background không phát `FinalTimedOut`/`CleanupTimedOut` | có | không áp dụng |
| `Settle` quay lại `Active` sau `ResetDone` | không áp dụng | có |
| `Reset` khi đang không `Active` trả `UnknownLease` | không áp dụng | có |
| Timeout `Settle` | `FinalTimedOut` sau `final_timeout` | `ResetTimedOut` sau `final_timeout` |
| Timeout `Cleanup` | `CleanupTimedOut` sau `cleanup_grace` | `CleanupTimedOut` sau `cleanup_grace` |
| Lỗi reset của session giữ sẵn làm pool unhealthy và `take()` trả `None` | đã có | cần thêm |
| `Cancel` ASR luôn hoãn event kết thúc (cả On-demand) | có | không áp dụng |

3. Test mới **chỉ** dùng `register_session` + `supervise_pending` + đọc hộp thư, để không phải viết lại ở ticket 02. Nếu cần, thêm helper `next_event` vào một module harness dùng chung trong `tests/`.
4. Thời gian trong test: dùng `WorkerRuntimeConfig` với `final_timeout`/`cleanup_grace` ngắn (ví dụ 20–50 ms) và provider giả chặn được bằng `Barrier`/kênh, không dùng `sleep` dài.

## Acceptance

- [ ] Bảng rà soát trong `## Comments`, nêu file:test cho từng ô.
- [ ] Mọi ô "có" hoặc "cần thêm" ở ma trận đều có test PASS trên baseline chưa refactor.
- [ ] Không đổi code production.
- [ ] `scripts/agent-test.sh targeted worker_runtime vela-server` và `package vela-server` PASS.

## Comments

### Evidence (2026-11-18)

Coverage inventory and additions:

- I1 Released: ASR `asr_final_failed_and_cancelled_acknowledgements_release_slots`; VAD `vad_closed_and_failed_acknowledgements_release_slots`. Late Released after quarantine for On-demand and Retained: `released_events_arriving_after_quarantine_do_not_reclaim_slots`.
- I2 quarantine keeps capacity and makes shutdown false: `released_events_arriving_after_quarantine_do_not_reclaim_slots` for both kinds and modes.
- I3 Retained Cancel/Close ordering: `retained_asr_cancel_and_vad_close_acknowledge_only_after_capacity_is_reusable`.
- I4 stale identity after unregister: `stale_terminal_events_release_asr_and_vad_slots_after_session_unregistration`.
- I5 full mailbox: `full_session_mailbox_does_not_block_supervision`.
- I6 invalid phase and QueueFull behavior: `invalid_phase_pushes_are_rejected_and_queue_full_does_not_arm_finish_or_reset`, `vad_push_is_rejected_while_reset_is_pending`, and `vad_queue_full_does_not_arm_reset_or_change_the_active_phase`.
- I7 background timeout suppression: `workers::asr::background::tests::asr_background_slot_does_not_emit_supervised_timeout_events`.
- Existing baseline coverage: ASR Final timeout `worker_runtime_review::final_timeout_fail_closes_the_affected_voice_session`; VAD Reset timeout `vad_reset_timeout_quarantines_the_worker_and_routes_the_fatal_event`; ASR Cleanup timeout `worker_runtime::cleanup_timeout_quarantines_the_exact_worker_instead_of_reusing_it`; VAD ResetDone to Active `worker_runtime::vad_reset_and_close_are_acknowledgement_barriers_before_a_slot_is_reused`; ASR retained reset failure `workers::asr::pool::tests::reset_failure_marks_retained_pool_unhealthy_without_replacement`.
- VAD retained reset failure on the unrefactored pool: `retained_vad_reset_failure_marks_pool_unhealthy_without_replacement`.
- VAD Cleanup timeout is covered by the new late-quarantine test.

Gates: `targeted worker_runtime vela-server` PASS (103s); `targeted worker_runtime_characterization vela-server` PASS (10 tests); `targeted asr_background_slot_does_not_emit_supervised_timeout_events vela-server` PASS (1 test); `package vela-server` PASS (954 library tests; total 401s). Per-file rustfmt check PASS. Workspace formatting was normalized in separate commit `b15e99fc`; `cargo fmt --all -- --check` PASS. Final `scripts/agent-test.sh full` PASS (612s). Code review found no remaining issue after fixes in `207b7edd`.
