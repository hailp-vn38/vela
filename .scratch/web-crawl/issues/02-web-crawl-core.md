# 02 — Crate `web-crawl`: lõi frontier và scope

Status: resolved
Type: task
Phase: B
Blocked by: —

## Bối cảnh

Mục 3.1 và 4 của [tài liệu thiết kế](../../../docs/web-crawl-design.md). Đây là crate thuần, không phụ thuộc `vela-server`, wiki hay SQLite.

## Việc cần làm

1. Tạo `crates/web-crawl`, thêm vào `members` của workspace, dùng `workspace.package` và `workspace.dependencies` (`url`, `tokio`, `tokio-util`, `async-trait`, `thiserror`, `serde`). Chọn crate parse HTML (`scraper` hoặc `html5ever`) để trích link.
2. Định nghĩa Interface ở `lib.rs` theo mục 4.1: `CrawlSpec` (kể cả `content_selector`), `Scope`, `ScopeRoot`, `UrlPattern`, `FetchRequest`, `FetchKind`, `FetchedPage`, `PageFetcher`, `FetchError`, `CrawlReport`, `StopReason`, `CrawledPage`, `KnownPages` (để trống phần validators cho ticket 04), `crawl()`. Các trường `render`, `auth_check`, `obey_robots`, `min_host_delay` có mặt nhưng logic do ticket 03, 06 làm; tạm thời bỏ qua chúng.
3. `scope.rs`: chuẩn hoá URL (bỏ fragment, hạ chữ host, bỏ cổng mặc định, sắp query) và kiểm tra `SameHost`/`UrlPrefix` + `exclude`.
4. `links.rs`: trích `<a href>`, resolve tương đối theo `<base>` và final URL; bỏ `mailto:`, `javascript:`, `tel:`.
5. `frontier.rs`: BFS theo depth, khử trùng theo URL đã chuẩn hoá, dừng ở `max_pages` (`StopReason::MaxPages`) hoặc khi `cancel` (`Cancelled`).
6. Crawl tuần tự, một request tại một thời điểm.
7. Ghi ADR mới trong `docs/adr/` (số kế tiếp, hiện là 0162): tách engine crawl thành crate thuần, Crawl Flow khai báo, lịch riêng không qua Schedule của `orchestrator-flow`. Dẫn về tài liệu thiết kế.

## Acceptance

- [ ] Test qua `crawl()` với fake `PageFetcher` dựng site trong bộ nhớ:
  - đi đúng thứ tự BFS và dừng ở `max_depth`;
  - không bao giờ gọi fetcher cho URL ngoài scope hoặc khớp `exclude` (C4);
  - không fetch trùng URL khác nhau chỉ ở fragment, hoa/thường host, cổng mặc định;
  - `max_pages` → `StopReason::MaxPages`; huỷ token → `Cancelled`;
  - lỗi fetcher một trang nằm trong `failed`, crawl tiếp các trang khác.
- [ ] Crate không phụ thuộc `vela-server` hay `sqlx`.
- [ ] ADR được ghi.
- [ ] `targeted <filter> web-crawl`, `package web-crawl` PASS.

## Comments

**2026-11-26 — implement-spec results.** Commit 654be441. Gates: targeted crawl 6 tests and cancellation test; package web-crawl 6 tests; clippy -D warnings. Final workspace gate scripts/agent-test.sh full: PASS (688s).
