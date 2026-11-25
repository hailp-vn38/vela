# 06 — `WaitUntil`, `PageLoad`, sửa bootstrap Muse

Status: ready-for-agent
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

- [ ] Test với CDP server giả: `navigate` chỉ trả về sau sự kiện tương ứng; timeout đúng; status lấy từ document chính, không từ subresource; redirect trả đúng `final_url`.
- [ ] Test Muse qua fake vẫn PASS.
- [ ] `targeted browser vela-server`, `package vela-server` PASS.

## Comments
