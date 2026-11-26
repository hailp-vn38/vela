# ADR 0162 — Tách engine thu thập web thành crate thuần

Status: Accepted, 2026-11-26.
Keeps: [ADR 0158](0158-single-startup-sequence-and-side-effect-free-router.md) cho thứ tự khởi động và quyền sở hữu background task.

## Context

Thu thập nhiều trang theo lịch cần một engine có thể kiểm thử độc lập với server, database và wiki. Cấu hình của mỗi site cũng cần được khai báo thành Crawl Flow; lịch thuộc server để không tạo một lượt LLM chỉ để khởi chạy crawler.

## Decision

1. Đặt frontier BFS, chuẩn hóa URL, kiểm tra scope, trích liên kết và hợp đồng `PageFetcher` trong crate thuần `web-crawl`.
2. Đưa Crawl Flow, storage, đăng nhập, scheduler và ghi nguồn wiki vào `vela-server`. Chiều phụ thuộc duy nhất là `vela-server` dùng `web-crawl`.
3. Mô tả mỗi site bằng Crawl Flow khai báo; một `CrawlService` thực thi các flow đó.
4. Lịch chạy do một loop riêng trong server quản lý, không dùng Schedule của `orchestrator-flow`.

Chi tiết hợp đồng và invariant nằm trong [thiết kế Web Crawl](../web-crawl-design.md).

## Consequences

- Engine được kiểm thử qua `crawl()` với fake `PageFetcher`, không cần SQLite, wiki hay mạng thật.
- Server sở hữu side effect, lịch và bí mật; crate `web-crawl` không phụ thuộc `vela-server`.
- Thay đổi lịch không yêu cầu sửa hoặc phát hành `orchestrator-flow`.
