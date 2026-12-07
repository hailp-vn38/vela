# 17: `orchestrator`: schedule và vòng scheduler

Status: resolved

**What to build:** Schedule one-shot và cron trên `orchestrator.db`, vòng scheduler do crate tự spawn (phương án B1), tính due time theo `Clock`.

Xem spec: [D1](../spec.md#d1-migration-0001-sửa-được-cho-tới-ticket-27). TK §3.3 (dòng `Clock`, đoạn **Scheduler**: B1), §4.1 (`task`).

**Blocked by:** 16

## Nguồn (`libs/orchestrator_task_rs/`)

| Phần | File |
|---|---|
| Kiểu | `src/types/schedule.rs` |
| API | `src/manager/schedule_api.rs` |
| Store | `src/store/{schedule_ops,schedule_query}.rs` |
| Scheduler | `src/runtime/scheduler.rs` |
| Schema | phần `schedules` trong `migrations/0001_init.sql` |

## Chi tiết

- Thêm bảng `schedules` vào `0001` (D1). `tasks.schedule_id` là khóa ngoại.
- Handle `orch.schedules()`: `create(CreateSchedule)`, `complete`, `pause`, `resume`, `delete`, `list(&ScheduleFilter)`, `get`. Mỗi hàm nhận `ScopeFilter` như ticket 16. Kiểu: `ScheduleKind` (one-shot, cron), `ScheduleActionKind`, `ScheduleSessionMode`, `ScheduleStatus`, `Priority`, `ScheduleView`. Đổi `related_wiki_links` → `references`.
- Vòng scheduler (B1): `build()` spawn, `shutdown()` dừng và join. Mỗi tick (`scheduler_tick`, mặc định 5s, cấu hình qua `OrchestratorConfig`) lấy schedule đến hạn theo `clock.now()`, tạo Task qua cùng đường `tasks().create` (cùng transaction như ticket 16), cập nhật `next_due_at`.
  - Cron tính theo `clock.now()` và timezone của schedule (hoặc `default_timezone`). Dùng crate cron mà flow đang dùng.
  - One-shot quá hạn lúc khởi động (máy tắt khi tới hạn): giữ hành vi của flow (chạy ngay hay bỏ, đọc `scheduler.rs`), ghi vào Comments.
  - Chống chạy trùng: cập nhật `next_due_at` và tạo Task trong cùng transaction.
- Sự kiện schedule (nếu flow có trong `TaskEvent`) đi qua feed chung. `services/notification_hub/bridge.rs` của server dùng `ScheduleView`: giữ các trường bridge đọc.

## Test

- Chuyển test schedule của `tests/integration/task_lifecycle.rs` và test inline/ở file riêng của `runtime/scheduler.rs`, `store/schedule_*`.
- Test thời gian dùng `FakeClock` cho wall clock và `tokio::time::pause` cho tick. Không test nào ngủ thật quá 100 ms. (Lệch có chủ đích: tick thật 10 ms, không `pause`, xem Comments.)
- Thêm:
  - `one_shot_fires_once_when_due` (FakeClock tới due, advance tick → đúng một Task).
  - `cron_next_due_follows_timezone` (cron `0 8 * * *`, timezone `Asia/Ho_Chi_Minh`).
  - `paused_schedule_does_not_fire`.
  - `shutdown_stops_scheduler_loop`.
  - `restart_does_not_double_fire` (build lại trên cùng store sau khi đã fire).

## Acceptance

- [x] Test trên xanh.
- [x] Không có API `next_due()` / `fire_due(now)` public (B2 bị bỏ).
- [x] `scripts/agent-test.sh package orchestrator` xanh.

## Comments

Triển khai (nhánh `worktree-agent-a33b455f210d8b9a1`).

- **Dependency mới** của `crates/orchestrator`: `cron 0.15.0`, `chrono-tz 0.10.4` (đã có trong `Cargo.lock`, cùng crate flow dùng).
- **Migration `0001`**: thêm bảng `schedules` ở cuối file; `tasks.schedule_id` thành `REFERENCES schedules(id) ON DELETE SET NULL`. Cột đổi tên: `next_run_at` -> `next_due_at`, `related_wiki_links` -> `references_json`; bỏ `flow_id`. Chạm chung với ticket 18 ở `lib.rs`, `run/mod.rs`, `run/builder.rs`, `0001_init.sql` (đều thêm ở cuối khối).
- **API**: `orch.schedules()` có `create/get/list/complete/pause/resume/delete`. `get/complete/pause/resume/delete` nhận `&ScopeFilter`; `create` nhận scope trong `CreateSchedule.scope`; `ScheduleFilter.scope` cho `list`. `target_agent` -> `root_agent`, `related_wiki_links` -> `references`. `ScheduleFilter.status` là enum (không còn chuỗi `"pending"` gồm cả `active`), thay bằng `active_only`. `ScheduleView` đổi `related_wiki_links/next_run_at` -> `references/next_due_at`, bỏ `flow_id`; bridge của server chỉ đọc `id, title, notes, last_run_at, updated_at` nên không ảnh hưởng.
- **Sự kiện**: thêm `TaskEvent::ReminderDue { schedule }` và `TaskEvent::ScheduleTriggered { schedule, spawned_task_id }` trên feed chung (giống flow).
- **Scheduler (B1)**: `build()` spawn vòng lặp, `shutdown()` hủy và join trước khi đóng admission. Tick cấu hình bằng `OrchestratorConfig::scheduler_tick` (mặc định 5s); `create`/`resume` đánh thức vòng lặp ngay. Không có `next_due()`/`fire_due(now)` public.
- **Tạo Task qua cùng đường**: tách `TaskCtx` (supervisor `Arc`, artifacts, tasks) khỏi `Tasks<'_>`; `Tasks::create` và scheduler cùng gọi `TaskCtx::create`. `Orchestrator.supervisor` thành `Arc<Supervisor>`.
- **Chống chạy trùng**: bản ghi fire (`UPDATE schedules ... WHERE next_due_at = <giá trị đã đọc> AND status IN (pending,active)`) nằm trong cùng transaction chèn Task (cả `create_task_with_first_turn` lẫn `create_queued_task`). Không khớp (đã fire/pause/xóa) thì rollback, không tạo Task.
- **Hành vi giữ nguyên từ flow**: (1) one-shot quá hạn lúc khởi động chạy ngay (test `overdue_one_shot_fires_on_startup`); (2) cron bỏ các mốc đã lỡ, chỉ tính mốc kế tiếp sau thời điểm fire; (3) spawn Task lỗi vẫn tính là đã fire (không có task), tránh retry mỗi tick; (4) cron sai khi fire thì chuyển `paused`; (5) `resume` one-shot trả về giờ cũ.
- **Lệch so với flow**: `compute_next_cron_ms` của flow dùng `max(after, now_ms())` theo đồng hồ thật; bản này tính theo mốc `after` truyền vào (lấy từ `Clock`). Lỗi dùng `ErrorCode::InvalidInput/NotFound`.
- **Test**: `tests/m9_schedules/*` (11 test, gồm 5 test ticket yêu cầu: `one_shot_fires_once_when_due`, `cron_next_due_follows_timezone` (ở cả `time_tests.rs` và m9), `paused_schedule_does_not_fire`, `shutdown_stops_scheduler_loop`, `restart_does_not_double_fire`) và `src/schedule/time_tests.rs` (3 test cron/due). `runtime/scheduler.rs` và `store/schedule_*` của flow không có test sẵn. Trong `task_lifecycle.rs` chỉ có đoạn `list_schedules` sau tool `reminder_create` (host tool nằm ngoài `orchestrator`): **không chuyển**, thêm khi có host tool ở ticket sau.
- **Test thời gian**: tick 10 ms thật + `FakeClock` cho wall clock; không dùng `tokio::time::pause` (poll DB tối đa 5s, không test nào ngủ quá 100 ms ở đường thành công). `shutdown_stops_scheduler_loop` dùng tick 1h để chứng minh `shutdown` đánh thức và join vòng lặp thay vì chờ tick.
- `package orchestrator` xanh, `check-crate-seams.sh` OK. `cargo clippy -p orchestrator -D warnings` có 54 lỗi có sẵn (không thuộc ticket, ví dụ clone trên `RequestLimits: Copy`), chưa sửa.
