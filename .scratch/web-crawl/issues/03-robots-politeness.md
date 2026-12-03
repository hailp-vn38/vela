# 03 — robots.txt và politeness theo host

Status: resolved
Type: task
Phase: B
Blocked by: 02

## Bối cảnh

Invariant C4 trong [spec](../spec.md). Mục 4.2 của tài liệu thiết kế: `min_host_delay` áp cho mọi request tới cùng host, kể cả robots.txt.

## Việc cần làm

1. `robots.rs`: khi `obey_robots = true`, lần đầu gặp một host thì fetch `/robots.txt` qua fetcher `http` với `FetchKind::Robots`, kể cả khi `RenderPolicy::Always`. `AuthCheck` không áp cho request này. Parse `User-agent` (khớp user agent của crawler, fallback `*`), `Allow`, `Disallow`, `Crawl-delay`. Dùng crate có sẵn nếu đủ, không tự viết parser nếu không cần.
2. robots.txt lỗi 4xx → coi như cho phép tất cả; 5xx hoặc lỗi mạng → coi như cấm host đó trong lần chạy này, ghi vào `failed`.
3. `politeness.rs`: giữ thời điểm request cuối theo host; trước mỗi request chờ đủ `max(min_host_delay, Crawl-delay)`. Dùng `tokio::time` để test dùng được `tokio::time::pause()`.
4. URL bị robots cấm không gọi fetcher, không tính vào `failed`.

## Acceptance

- [ ] Test qua `crawl()` với fake fetcher và thời gian ảo:
  - URL `Disallow` không bao giờ được fetch;
  - `obey_robots = false` bỏ qua robots;
  - khoảng cách giữa hai lần fetch cùng host ≥ `min_host_delay`, và ≥ `Crawl-delay` khi nó lớn hơn;
  - robots 404 → crawl bình thường; robots 503 → không fetch trang nào của host;
  - robots.txt luôn được gửi qua `http` với `FetchKind::Robots`, không qua `rendered`; robots 401 không dừng crawl bằng `AuthRequired`.
- [ ] `targeted <filter> web-crawl`, `package web-crawl` PASS.

## Comments

**2026-11-26 — implement-spec results.** Commit 2857f405. Gates: targeted crawl 13 tests; package web-crawl 13 tests. Final workspace gate scripts/agent-test.sh full: PASS (688s).
