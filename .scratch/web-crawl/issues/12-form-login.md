# 12 — Strategy `form`

Status: ready-for-human
Type: task
Phase: E
Blocked by: 11, browser-module 13

## Bối cảnh

Mục 6.1–6.2 của tài liệu thiết kế. Không có login tương tác (obscura headless, không dùng Chromium); `captured_cookies` chỉ bằng import (ticket 10). Cần người vì phải thử trên site thật có login. Invariant S4, S5, S7.

## Việc cần làm

1. `site_auth/login.rs` strategy `form`: mở session `SiteAuth`, điều hướng `login_url`, điền `username_selector`/`password_selector` bằng `{username, password}` giải từ `crawl_flows.credential` (JSON base64 đã seal, mục 6.3 tài liệu thiết kế), bấm `submit_selector`, chờ load, chạy `verify`, lưu cookie. Đây là chỗ duy nhất được gửi request khác GET (S5).
2. `session_for` với `form`: chưa có phiên hoặc phiên chết → login tự động một lần; lỗi → `NeedsHuman` (S7).
3. Mật khẩu không bao giờ nằm trong biểu thức JS được log hay trong lỗi trả ra (S4); điền giá trị qua `BrowserSession::call_function` (browser-module 13) với tham số, không nối chuỗi vào script.
4. Admin API: trạng thái login gần nhất của flow (`Ready`, `LoginFailed` kèm lý do đã lọc bí mật).

## Acceptance

- [ ] Test với fake `Browser`: form login thành công lưu cookie; sai mật khẩu → `LoginFailed` rồi `needs_login`, không thử lần hai trong cùng run; chuỗi lỗi và log không chứa mật khẩu.
- [ ] Thử thủ công: một site thật với `form` qua obscura, ghi bằng chứng.
- [ ] `targeted <filter> vela-server`, `package vela-server` PASS.

## Comments
