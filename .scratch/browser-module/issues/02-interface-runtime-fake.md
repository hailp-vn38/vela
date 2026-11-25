# 02 — Interface, `BrowserRuntime`, fake

Status: ready-for-agent
Type: task
Phase: 1
Blocked by: —

## Bối cảnh

Mục 5, 7.1 và 14.3 của [tài liệu thiết kế](../../../docs/chromium-browser-module-implementation-guide.md). Invariant R1, R3, R5, R8.

## Việc cần làm

1. Tạo `crates/vela-server/src/browser/mod.rs` với `BrowserRole` (`Crawl`, `Trusted`; `SiteAuth` thêm ở ticket 13; không có `Interactive`), `BrowserAvailability`, `SessionRequest`, `ResourceKind`, `WaitUntil`, `PageLoad`, `Browser`, `BrowserSession`, `BrowserError` theo mục 5. Riêng `cookies()` dùng luôn dạng cuối của mục 14.3 (`Vec<BrowserCookie>`, `value: SecretString` từ `config/providers.rs`) để Muse chỉ chuyển một lần ở ticket 05.
2. Chuyển `CookieParam` (kèm `Debug` redact value) từ `muse/cdp/mod.rs` sang `browser`; `muse/cdp/` tạm `use` lại từ `browser` cho tới ticket 05.
3. `runtime.rs`: `BrowserRuntime` giữ adapter theo role và `Semaphore` theo `max_sessions`; `acquire_timeout` → `Busy`; suất trả lại khi session đóng hoặc drop. Role không có adapter → `Unavailable`.
4. `browser::init(config)` và `browser::shared()` theo mẫu `OnceLock` của `SystemLogHub::global()` (`services/system/logs/mod.rs`); chưa init → bản `Unavailable` cho mọi role. `init` gọi lại không panic: lần đầu thắng, lần sau bị bỏ qua (test dựng app nhiều lần trong một process qua `app::Startup`).
5. Kiểm `Crawl` + cookie → lỗi trước khi chạm adapter (R5).
6. Fake adapter dùng chung cho test (`#[cfg(test)]` module riêng), ghi lại lệnh đã nhận, cho phép lập trình kết quả `navigate`/`evaluate_json`/`cookies`/lỗi. Hiện **chưa có fake browser nào** trong repo: test Muse đi nhánh `#[cfg(test)]` trả `None` cho engine, nên tier 3 chưa có test (ticket 05 bổ sung).
7. Chưa có adapter thật trong ticket này.

## Acceptance

- [ ] Test qua `BrowserRuntime` với fake: giới hạn session, `Busy` sau timeout, suất được trả khi `close()` và khi drop, role chưa cấu hình → `Unavailable`, `Crawl` + cookie bị từ chối.
- [ ] `shared()` trước `init` trả `Unavailable`; gọi `init` hai lần không panic.
- [ ] `format!("{:?}")` của `CookieParam` và `BrowserCookie` không chứa value (R6).
- [ ] Module `browser` không import gì từ Muse hay `llm_gateway`.
- [ ] `targeted browser vela-server`, `package vela-server` PASS.

## Comments
