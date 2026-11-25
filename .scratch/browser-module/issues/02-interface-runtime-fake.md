# 02 — Interface, `BrowserRuntime`, fake

Status: ready-for-agent
Type: task
Phase: 1
Blocked by: —

## Bối cảnh

Mục 5, 7.1 và 14.3 của [tài liệu thiết kế](../../../docs/chromium-browser-module-implementation-guide.md). Invariant R1, R3, R5, R8.

## Việc cần làm

1. Tạo `crates/vela-server/src/browser/mod.rs` với `BrowserRole` (`Crawl`, `Trusted`; `SiteAuth` thêm ở ticket 13; không có `Interactive`), `BrowserAvailability`, `SessionRequest`, `WaitUntil`, `PageLoad`, `Browser`, `BrowserSession`, `BrowserError` theo mục 5.
2. `runtime.rs`: `BrowserRuntime` giữ adapter theo role và `Semaphore` theo `max_sessions`; `acquire_timeout` → `Busy`; suất trả lại khi session đóng hoặc drop. Role không có adapter → `Unavailable`.
3. `browser::init(config)` và `browser::shared()` theo mẫu `SharedGatewayHub::global()`; chưa init → bản `Unavailable` cho mọi role.
4. Kiểm `Crawl` + cookie → lỗi trước khi chạm adapter (R5).
5. Fake adapter dùng chung cho test (`#[cfg(test)]` module riêng hoặc `test-support`), ghi lại lệnh đã nhận, cho phép lập trình kết quả `navigate`/`evaluate_json`/lỗi. Đưa fake hiện có ở `services/llm_gateway/tests.rs` (tìm bằng grep) về đây trong ticket 05.
6. Chưa có adapter thật trong ticket này.

## Acceptance

- [ ] Test qua `BrowserRuntime` với fake: giới hạn session, `Busy` sau timeout, suất được trả khi `close()` và khi drop, role chưa cấu hình → `Unavailable`, `Crawl` + cookie bị từ chối.
- [ ] `shared()` trước `init` trả `Unavailable`.
- [ ] Module `browser` không import gì từ Muse hay `llm_gateway`.
- [ ] `targeted browser vela-server`, `package vela-server` PASS.

## Comments
