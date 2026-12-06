# 17: `orchestrator`: schedule và vòng scheduler

Status: ready-for-agent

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
- Test thời gian dùng `FakeClock` cho wall clock và `tokio::time::pause` cho tick. Không test nào ngủ thật quá 100 ms.
- Thêm:
  - `one_shot_fires_once_when_due` (FakeClock tới due, advance tick → đúng một Task).
  - `cron_next_due_follows_timezone` (cron `0 8 * * *`, timezone `Asia/Ho_Chi_Minh`).
  - `paused_schedule_does_not_fire`.
  - `shutdown_stops_scheduler_loop`.
  - `restart_does_not_double_fire` (build lại trên cùng store sau khi đã fire).

## Acceptance

- [ ] Test trên xanh.
- [ ] Không có API `next_due()` / `fire_due(now)` public (B2 bị bỏ).
- [ ] `scripts/agent-test.sh package orchestrator` xanh.

## Comments
