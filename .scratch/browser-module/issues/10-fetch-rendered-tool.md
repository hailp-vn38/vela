# 10 — `fetch_rendered` và tool `fetch_rendered_html`

Status: ready-for-agent
Type: task
Phase: 3
Blocked by: 06, 07

## Bối cảnh

Mục 6 và 6.1 của [tài liệu thiết kế](../../../docs/chromium-browser-module-implementation-guide.md). Đây là đường cho agent lấy một trang cần JavaScript; crawl theo lịch dùng `RenderedFetcher` riêng (web-crawl 11), không dùng tool này.

## Việc cần làm

1. `browser/crawl.rs`: `fetch_rendered(browser, url, limits)` theo mục 6: chỉ `http`/`https`, không userinfo, từ chối IP private/loopback/link-local sau khi phân giải, chặn ảnh/media/font, role `Crawl`, giới hạn `max_html_bytes`, luôn đóng session.
2. `HostTool` `fetch_rendered_html`: gọi `fetch_rendered`, lưu HTML thành artifact như `fetch_html`, rồi `HtmlWorkspace::insert_cached_html(url, html)`.
3. Lấy `HtmlWorkspace` qua field public `WorkspaceToolKit::html_workspace` (`orchestrator-flow` 0.6.1, đã kiểm 2026-11-25); toolkit dựng ở `services/task_flow/mod.rs` (`WorkspaceToolKit::new(...).with_html_work_dir(...)`). Không cần sửa thư viện.
4. Đăng ký tool (tìm `register_tool` trong `services/task_flow/mod.rs`), thêm vào mọi danh sách đang có `fetch_html` trong `agent_settings/specs.rs` (grep `"fetch_html"`, gồm `SOURCE_COLLECTOR_TOOLS`).
5. Cập nhật `builtin-skills/web-fetch-policy/SKILL.md`: chỉ dùng `fetch_rendered_html` khi `fetch_html` cho trang rỗng do cần JavaScript.
6. Role `Crawl` `Unavailable` → tool trả lỗi rõ ràng, không fallback ngầm.

## Acceptance

- [ ] Test `fetch_rendered` với fake: URL bị từ chối, session luôn đóng kể cả khi lỗi, giới hạn kích thước.
- [ ] Test tool: HTML vào `HtmlWorkspace`, `html_extract_*` đọc được theo cùng URL.
- [ ] Trên homelab (obscura): agent lấy được nội dung một trang chỉ render bằng JS qua `fetch_rendered_html` rồi `html_extract_article`.
- [ ] `targeted fetch_rendered vela-server`, `package vela-server` PASS.

## Comments
