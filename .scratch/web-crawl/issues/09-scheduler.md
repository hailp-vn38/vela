# 09 — Scheduler cron

Status: resolved
Type: task
Phase: C
Blocked by: 08

## Bối cảnh

Mục 7 của tài liệu thiết kế: loop riêng trong server, không dùng Schedule của `orchestrator-flow`.

## Việc cần làm

1. `services/crawl/scheduler.rs`: task nền mỗi 60 giây đọc flow `enabled` có `schedule`, tính lần chạy kế theo `timezone` (crate `cron` + `chrono-tz`) từ `queued_at` của run gần nhất; chưa có run thì từ `enabled_at`.
2. Đến hạn → `CrawlService::run(flow_id, Trigger::Schedule)`. Flow khác đang chạy → xếp chờ, không chạy chồng.
3. Lỡ nhiều lần (server tắt) → chỉ chạy một lần bù.
4. Khởi động qua đúng trình tự startup hiện có (ADR 0158), dừng khi shutdown.
5. Tách phần tính "flow nào đến hạn" thành hàm thuần nhận `now` để test không phụ thuộc đồng hồ thật.

## Acceptance

- [ ] Test hàm thuần: đến hạn, chưa đến hạn, lỡ ba lần chỉ trả một lần chạy, timezone khác UTC, flow mới bật chưa có run không chạy ngay mà chờ mốc cron kế sau `enabled_at`.
- [ ] Test tích hợp với `tokio::time::pause()`: flow đến hạn được chạy đúng một lần.
- [ ] `targeted <filter> vela-server`, `package vela-server` PASS.

## Comments

**2026-11-26 — implement-spec results.** Commit 07a95520 (timer-test review fix 71959cb1). Gates: targeted scheduler 7 tests; targeted crawl 42 tests; package vela-server; real 60-second scheduler loop test. Final workspace gate scripts/agent-test.sh full: PASS (688s).
