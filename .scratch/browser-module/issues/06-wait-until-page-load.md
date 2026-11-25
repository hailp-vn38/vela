# 06 — `WaitUntil`, `PageLoad`, sửa bootstrap Muse

Status: resolved
Type: task
Phase: 2
Blocked by: 05

## Bối cảnh

Lỗi 4 ở mục 2.2 của [tài liệu thiết kế](../../../docs/chromium-browser-module-implementation-guide.md): `navigate` không chờ load, JS có thể chạy trên trang challenge.

## Việc cần làm

1. `navigate(url, wait, timeout)` dùng sự kiện từ ticket 03: `Committed` (frame navigated), `DomContentLoaded`, `Load` (`Page.lifecycleEvent`/`loadEventFired`).
2. `PageLoad.http_status` lấy từ `Network.responseReceived` của document chính (`type = Document`, đúng `loaderId`); `final_url` sau redirect.
3. Chặn resource theo `block_resources` (Image, Media, Font) bằng `Fetch` hoặc `Network.setBlockedURLs`; nếu endpoint không hỗ trợ thì bỏ qua và log một lần.
4. Bootstrap Muse dùng `WaitUntil::Load`.

## Acceptance

- [x] Test với CDP server giả: `navigate` chỉ trả về sau sự kiện tương ứng; timeout đúng; status lấy từ document chính, không từ subresource; redirect trả đúng `final_url`.
- [x] Test Muse qua fake vẫn PASS.
- [x] `targeted browser vela-server`, `package vela-server` PASS.

## Comments

**2026-11-26 — tích hợp vào `feat/browser-module` tại `8366c357` (ticket code `812640aa`).** `targeted browser_session_` PASS 13/13; explicit Fetch fallback test PASS 1/1; schema capability PASS 1/1; reconnect fixture PASS 1/1; resource-blocking skip PASS 2/2 và warning-once PASS 1/1. `targeted browser vela-server` exit 0 (2 test lib chạy, 13 filtered; admin integration target 0/5). `package vela-server` PASS exit 0 (567s). `rustfmt --check` và `git diff --check` PASS. Obscura real-browser smoke vẫn phụ thuộc ticket 09/human.
