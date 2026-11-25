# 07 — `ConnectedBrowser`, config, lifecycle

Status: ready-for-agent
Type: task
Phase: 1
Blocked by: 03

## Bối cảnh

Mục 7.2, 14.1, 14.6, 14.7 của [tài liệu thiết kế](../../../docs/chromium-browser-module-implementation-guide.md). Đây là adapter thật duy nhất; dùng cho cả production và máy dev.

## Việc cần làm

1. `browser/connected.rs`: lấy WebSocket URL từ `/json/version` với `Host: localhost`, thay host trong URL trả về bằng endpoint cấu hình; kết nối lười, tự nối lại; không bao giờ spawn process.
2. Khi kết nối, dispose mọi browser context không thuộc runtime hiện tại.
3. Mất kết nối giữa session → `Crashed`; mở session mới tự nối lại.
4. Dò khả năng khi kết nối (`Fetch`, lifecycle events, `Storage`/`Network` cookies), lưu lại cho ticket 06/13. Thiếu khả năng thì xử lý theo mục 14.6, không rẽ nhánh theo tên engine.
5. Config `[browser]`: `max_sessions`, `acquire_timeout_secs`, `[browser.crawl]`, `[browser.trusted]`, `[browser.site_auth]` với chỉ `kind = "connect"` + `endpoint`. Validate: không hai role cùng endpoint (B4), so sánh sau khi chuẩn hoá scheme/host/port. Cập nhật `config.example.toml` và `docker/config.prod.example.toml`.
6. Không có tên engine trong code hay config.
7. Lifecycle: `browser::init` gọi trong `app::Startup` (`app/startup.rs`, ADR 0158) sau bước validate config, trước services; `BrowserRuntime::shutdown` gọi từ `RuntimeLifecycle::shutdown` (`lifecycle.rs`). Shutdown đóng mọi session đang mở và không mở session mới.

## Acceptance

- [ ] Test với HTTP + WebSocket server giả: thay host trong URL, gửi `Host: localhost`, nối lại sau khi mất kết nối, dọn context lạ, `Crashed` giữa session, dò khả năng.
- [ ] Test config: hai role cùng endpoint → lỗi khi init; role thiếu → `Unavailable`; `kind` khác `connect` → lỗi.
- [ ] Test: sau `shutdown`, `open_session` trả lỗi và session đang mở đã được đóng.
- [ ] Thử tay với obscura chạy cục bộ: mở session, điều hướng, đóng.
- [ ] `targeted browser vela-server`, `targeted config vela-server`, `package vela-server` PASS.

## Comments
