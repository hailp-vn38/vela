# 06 — `WorkerSupervisor` theo dõi `dyn Supervised`

Status: resolved
Type: task
Phase: B
Blocked by: 01

## Bối cảnh

`WorkerSupervisor` giữ `Vec<Weak<AsrWorkerRuntime>>` và `Vec<Weak<VadWorkerRuntime>>`, vòng lặp lặp lại hai lần. Thiết kế ở mục 3.5.

## Việc cần làm

1. Thêm trait `Supervised` (`pub(in crate::workers)`) gồm `attach_supervisor`, `supervise_pending`, `next_timeout_deadline`.
2. Cài cho `AsrWorkerRuntime` và `VadWorkerRuntime`. Nếu ticket 04/05 đã xong thì cài một lần cho `SlotRuntime<K>`.
3. Supervisor giữ một `Mutex<Vec<Weak<dyn Supervised>>>`; vòng lặp tính deadline nhỏ nhất qua mọi runtime còn sống.
4. Giữ `start`, `start_many`, `observe_asr`, `observe_vad` làm hàm mỏng để không phải sửa `app/state.rs` và `services/provider/runtime/factory/mod.rs`; thêm `observe(Arc<dyn Supervised>)` ở mức crate.
5. Không đổi thứ tự xử lý: các runtime được `supervise_pending` trước, rồi mới tính deadline.

## Acceptance

- [ ] Supervisor không còn nhắc tới kiểu ASR/VAD cụ thể ngoài các hàm mỏng.
- [ ] Runtime bị drop được loại khỏi danh sách (Weak) như cũ; test cho việc này có trong ticket 01 hoặc được thêm ở đây.
- [ ] `targeted supervis vela-server`, `targeted worker_runtime vela-server`, `package vela-server` PASS.

## Comments

### Implementation evidence

- Commit `3552883c` (`refactor(workers): generalize runtime supervision`), merged into integration as `ca57a550`.
- `WorkerSupervisor` now stores `Weak<dyn Supervised>` and uses one `Supervised` implementation for `SlotRuntime<K>`. The loop supervises pending work before recomputing its earliest deadline.
- `targeted supervis`, `targeted worker_runtime` (5 tests), `check vela-server`, scoped rustfmt, and `git diff --check`: PASS.
- `package vela-server`: PASS on retry (433s). The first run stopped with OS error 28 (`ENOSPC`); removing only generated `target` directories from already-passing ticket 03/04 worktrees freed space. Source branches/worktrees were preserved.
- Final `scripts/agent-test.sh full`: PASS (612s).
