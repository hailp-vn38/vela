# 11 — `RenderedFetcher` trên role `Crawl`/`SiteAuth`

Status: ready-for-agent
Type: task
Phase: E
Blocked by: 01, 10, browser-module 07, browser-module 13

## Bối cảnh

Mục 6.4 của tài liệu thiết kế. Role `SiteAuth`, `allowed_hosts` và việc chặn host do [browser-module 13](../../browser-module/issues/13-site-auth-role.md) làm; ticket này chỉ dùng chúng. Endpoint là obscura; kết luận ticket 01 (A1, A3, A5) quyết định phạm vi render với flow có auth. Invariant S1, S2, S3.

## Việc cần làm

1. `services/crawl/rendered.rs`: `RenderedFetcher` implement `web_crawl::PageFetcher` trên `BrowserSession`: mỗi lần chạy flow mở **một** session (S3), dùng lại cho mọi trang của lần chạy, đóng khi kết thúc kể cả khi lỗi. Flow không có auth dùng role `Crawl` và không gửi cookie (S2).
2. Mở session `SiteAuth` với `allowed_hosts` của flow và cookie jar của `SiteSession` trong `SessionRequest.cookies`.
3. `fetchers::build` truyền `RenderedFetcher` khi `render ≠ never` và browser `available`.
4. Ánh xạ `BrowserError::HostNotAllowed` sang `FetchError::Blocked`; `Unavailable`/`Busy` sang `FetchError::Unavailable`.

## Acceptance

- [ ] Test với fake `Browser`:
  - flow không auth mở role `Crawl` không cookie; flow có auth mở `SiteAuth` với đúng `allowed_hosts` (S1, S2);
  - một lần chạy mở đúng một session và luôn đóng nó, kể cả khi crawl dừng `AuthRequired`;
  - `render = "when_empty"` dùng browser chỉ cho trang rỗng.
- [ ] Thử thủ công với obscura trên một flow, ghi bằng chứng dưới Comments.
- [ ] `targeted <filter> vela-server`, `package vela-server` PASS.

## Comments
