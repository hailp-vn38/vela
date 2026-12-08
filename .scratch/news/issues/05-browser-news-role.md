# 05 — Role `News` trong `crate::browser` và `PageSource` của vela

Status: ready-for-agent
Type: task
Blocked by: 01, 02

Thêm `BrowserRole::News` và `[browser.news]` vào config (kèm `config.example.toml`). Thêm vào `BrowserSession` method có kiểu `page_markdown(selector, max_bytes)` (gọi `LP.dump` khi có selector, `LP.getMarkdown` khi không; lỗi `InvalidParams` → `None`) và `page_status()`; không mở CDP thô. Cài đặt `PageSource`/`LoadedPage` trong vela-server: session role `News`, chặn ảnh/media/font, `WaitUntil::Load`.
