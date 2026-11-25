# 09 — Scheduler cron

Status: ready-for-agent
Type: task
Phase: C
Blocked by: 08

## Bối cảnh

Mục 7 của tài liệu thiết kế: loop riêng trong server, không dùng Schedule của `orchestrator-flow`.

## Việc cần làm

1. `services/crawl/scheduler.rs`: task nền mỗi 60 giây đọc flow `enabled` có `schedule`, tính lần chạy kế từ `last_run_started_at` theo `timezone` bằng crate `cron`.
2. Đến hạn → `CrawlService::run(flow_id, Trigger::Schedule)`. Flow khác đang chạy → xếp chờ, không chạy chồng.
3. Lỡ nhiều lần (server tắt) → chỉ chạy một lần bù.
4. Khởi động qua đúng trình tự startup hiện có (ADR 0158), dừng khi shutdown.
5. Tách phần tính "flow nào đến hạn" thành hàm thuần nhận `now` để test không phụ thuộc đồng hồ thật.

## Acceptance

- [ ] Test hàm thuần: đến hạn, chưa đến hạn, lỡ ba lần chỉ trả một lần chạy, timezone khác UTC.
- [ ] Test tích hợp với `tokio::time::pause()`: flow đến hạn được chạy đúng một lần.
- [ ] `targeted <filter> vela-server`, `package vela-server` PASS.

## Comments
