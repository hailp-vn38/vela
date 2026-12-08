# 05 — Role `News` trong `crate::browser` và `PageSource` của vela

Status: resolved
Type: task
Blocked by: 01, 02

Thêm `BrowserRole::News` (như `Crawl`: không cookie, `allowed_hosts` rỗng) và `[browser.news]` vào config (kèm `config.example.toml`, endpoint mẫu `127.0.0.1`). Thêm vào `BrowserSession` method có kiểu `page_markdown(selector, max_bytes)` (gọi `LP.dump` khi có selector, `LP.getMarkdown` khi không; lỗi `InvalidParams` → `None`), `page_status()` và `limit_loading()` (`LP.configureLoading` tắt ảnh, media); không mở CDP thô. `probe_capabilities` gọi `LP.version` và ghi `BrowserCapabilities.lp`; không có `LP` thì các method trả "không hỗ trợ" ngay. Cài đặt `PageSource`/`LoadedPage` trong vela-server: session role `News`, không dùng `block_resources` (cần `Fetch`, chưa kiểm chứng trên Lightpanda), `WaitUntil::Load`; trả `PageError` khi status khác 2xx, `botChallenge`/`navigateError`, hoặc host của `final_url` là địa chỉ nội bộ.

Xong khi: test session với CDP giả trong `browser/tests` (có và không có `LP`, selector không khớp → `None`, status 403 và `botChallenge` → `PageError`, `final_url` nội bộ → `PageError`) chạy qua `scripts/agent-test.sh`.

## Comments

- 2026-12-09: Hoàn tất role `News`, typed LP methods và `PageSource`. `scripts/agent-test.sh targeted browser_session_ vela-server` PASS (25/25), `scripts/agent-test.sh targeted news_page_source vela-server` PASS (3/3), `scripts/agent-test.sh check vela-server` PASS, `git diff --check` PASS. Clippy hiện còn FAIL do dead code `News::store`, `ArticleInsert`, `Store::insert_article` từ ticket 02 khi ticket 03 chưa tích hợp; sẽ chạy lại sau ticket 03.
