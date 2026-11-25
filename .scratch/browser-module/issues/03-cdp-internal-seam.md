# 03 — `cdp.rs`: internal seam và sự kiện

Status: resolved
Type: task
Phase: 1
Blocked by: 02

## Bối cảnh

Mục 7.4 của [tài liệu thiết kế](../../../docs/chromium-browser-module-implementation-guide.md). Hiện `muse/cdp/session.rs` bỏ sự kiện CDP (lỗi 4) và chưa có test (lỗi 9). Invariant R4, R7.

## Việc cần làm

1. Chuyển client WebSocket CDP từ `providers/llm/gateway/muse/cdp/session.rs` sang `browser/cdp.rs`, `pub(in crate::browser)`.
2. Ghép response theo `id`; mọi lệnh có timeout; kết nối đóng → mọi lệnh đang chờ nhận lỗi ngay.
3. Sự kiện đi vào kênh có giới hạn theo `sessionId`; đầy thì bỏ sự kiện cũ nhất và đếm số bị bỏ, không chặn vòng đọc.
4. Cho đặt header `Host` khi kết nối WebSocket (cần cho `ConnectedBrowser`). Không giả định hành vi riêng của Chromium; lệnh nào endpoint không hỗ trợ thì trả `Protocol` rõ ràng.
5. `browser/session.rs`: `BrowserSession` trên CDP: mỗi session tạo một browser context + một target, attach flatten; `close()` dispose context, idempotent; `Drop` dọn best-effort qua task nền. Bỏ cache context theo key (sửa race `get_or_create_context`).
6. Giữ `muse/cdp/` chạy song song tới ticket 05; không đổi hành vi Muse ở ticket này.
7. Trước ticket 06, `navigate` trả về ngay sau response của `Page.navigate` với mọi `WaitUntil` (đúng hành vi hiện tại), `PageLoad.http_status = None`, `final_url` lấy qua `Runtime.evaluate("location.href")`. Ticket 06 thay bằng chờ sự kiện.

## Acceptance

- [x] Test với WebSocket server giả trong test: ghép response đúng khi trả lệch thứ tự, timeout, đóng kết nối giữa lệnh, sự kiện đến đúng session, kênh đầy không chặn.
- [x] `close()` gọi hai lần chỉ gửi một `disposeBrowserContext`.
- [x] Không kiểu nào trong `cdp.rs` là `pub` ra ngoài `crate::browser`.
- [x] `targeted browser vela-server`, `package vela-server` PASS.

## Comments

**2026-11-25 — tích hợp vào `feat/browser-module` tại `7bbc363c`.** `targeted browser vela-server` PASS; explicit `targeted browser_cdp_ vela-server` PASS (7/7) và `targeted browser_session_ vela-server` PASS (2/2); `package vela-server` PASS (922s). `rustfmt --check`, `git diff --check` và `git diff --cached --check` PASS. Test endpoint obscura thật chưa chạy; thuộc ticket 09.
