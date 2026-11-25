# 13 — Role `SiteAuth` và interface cho crawl

Status: ready-for-agent
Type: task
Phase: 5
Blocked by: 06, 07

## Bối cảnh

Mục 14.1, 14.3 và 14.5 của [tài liệu thiết kế](../../../docs/chromium-browser-module-implementation-guide.md). Caller: `site_auth` và `RenderedFetcher` của crawl (web-crawl 11, 12). Invariant B1–B5, R6.

## Việc cần làm

1. Thêm `BrowserRole::SiteAuth`, `SessionRequest.allowed_hosts`, `BrowserError::HostNotAllowed`.
2. Kiểm ở `open_session`: B1 (allowed_hosts theo role), B5 (cookie thuộc allowed_hosts).
3. B2: `navigate` tới host ngoài danh sách → `HostNotAllowed`; theo dõi sự kiện frame navigation, trang tự đi ra ngoài → lỗi ở lệnh kế tiếp và đóng session.
4. B3: nếu endpoint có `Fetch` (dò ở ticket 07) thì `failRequest` cho host ngoài danh sách; nếu không thì warn một lần. Dùng chung một handler `Fetch` với việc chặn resource của ticket 06 (một `Fetch.enable` mỗi session, gộp pattern), không bật hai lần.
5. `call_function(function_declaration, args, timeout)` qua `Runtime.callFunctionOn`; tham số và giá trị trả về không vào log, `Debug`, lỗi (R6).
6. `cookies()` đã có dạng `Vec<BrowserCookie>` từ ticket 02; ở đây chỉ kiểm thuộc tính đầy đủ (`expires`, `http_only`, `same_site`) đọc đúng từ CDP cho caller crawl.

## Acceptance

- [ ] Test với fake/CDP giả: B1, B2 (cả điều hướng do trang tự làm), B5; B3 khi có và không có `Fetch`.
- [ ] Test `call_function`: lỗi JS không chứa giá trị tham số; `format!("{:?}")` của cookie không chứa value.
- [ ] Test Muse vẫn PASS.
- [ ] Test browser thật (ticket 09) thêm case `SiteAuth` chặn host ngoài danh sách.
- [ ] `targeted browser vela-server`, `package vela-server` PASS.

## Comments
