# 07 — `ConnectedBrowser`, config, lifecycle

Status: ready-for-human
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

- [x] Test với HTTP + WebSocket server giả: thay host trong URL, gửi `Host: localhost`, nối lại sau khi mất kết nối, dọn context lạ, `Crashed` giữa session, dò khả năng.
- [x] Test config: hai role cùng endpoint → lỗi khi init; role thiếu → `Unavailable`; `kind` khác `connect` → lỗi.
- [x] Test: sau `shutdown`, `open_session` trả lỗi và session đang mở đã được đóng.
- [ ] Thử tay với obscura chạy cục bộ: mở session, điều hướng, đóng.
- [x] `targeted browser vela-server`, `targeted config vela-server`, `package vela-server` PASS.

## Comments

**2026-11-25 — triển khai đã tích hợp trên `feat/browser-module` tại `73afafe6`; chờ manual smoke.** `targeted browser vela-server` PASS; targeted `browser_config_` PASS (4/4), `browser_runtime_config` PASS (1/1), `connected_browser_` PASS (2/2), capability partial-schema PASS (1/1), shutdown PASS (1/1); `package vela-server` final rerun PASS (4288s). Một package run trước đó timeout ở test hiện có `speechoutput_tracer::delivery::public_abort_with_bounded_lanes_sends_one_stop_then_writer_stays_quiet`; chạy riêng PASS (1/1) và package rerun PASS. `targeted config vela-server` PASS nhưng filter khớp 0 test. `rustfmt --check` cho file đã sửa và `git diff --check` PASS; `cargo fmt --all -- --check` vẫn báo khác biệt format ngoài phạm vi.

Manual smoke chưa chạy: `BROWSER_TEST_ENDPOINT` không cấu hình, không tìm thấy process/container obscura cục bộ, và `127.0.0.1:9222/json/version` không có listener. Vì vậy ticket đang `ready-for-human` cho bước mở session, điều hướng, đóng qua obscura thật.

**2026-11-26 — sửa `Host` sau khi thử với obscura v0.2.7 thật.** Obscura từ chối `Host: localhost` (không cổng); `ConnectedBrowser` giờ gửi `localhost:<port endpoint>` cho cả `/json/version` và WebSocket. `targeted connected_browser_ vela-server` PASS (2/2). Smoke qua image `docker/browser.Dockerfile` (cổng publish `127.0.0.1:9222`): `/json/version` và `Target.createBrowserContext` chạy. Chưa chạy bước mở session → điều hướng → đóng bằng `ConnectedBrowser` (cần test của ticket 09).
