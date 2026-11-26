# 10 — `site_auth`: import cookie, `needs_login`

Status: resolved
Type: task
Phase: D
Blocked by: 08

## Bối cảnh

Mục 6 của tài liệu thiết kế. Ticket này làm `SiteSessions` với strategy `captured_cookies` qua đường import (không cần browser), lưu cookie jar mã hoá, trạng thái `needs_login`, thông báo, và retry một lần. Invariant S1, S4, S7.

## Việc cần làm

1. `site_auth/store.rs`: cookie jar serialize JSON, base64 URL-safe, rồi `SecretResolver::seal(…, "crawl_session:<id>")` vào `crawl_sessions.sealed_jar` (mẫu token bundle trong `llm_gateway/types.rs`; `valid_input` không nhận khoảng trắng, tối đa 32 KiB). Chỉ giữ cookie thuộc `allowed_hosts`; jar quá giới hạn → từ chối import.
2. `site_auth/mod.rs`: `SiteSessions::{session_for, invalidate, import_cookies, status}` theo mục 6.2. Không có đăng nhập tương tác. `SiteSession` opaque, `Debug` redact.
3. `site_auth/verify.rs`: kiểm phiên bằng HTTP GET `verify.url` với cookie: `not_redirect_to` kiểm final URL; `logged_in_selector` kiểm selector trên HTML. Phiên chết → `NeedsHuman` với `captured_cookies`.
4. `import_cookies`: nhận JSON kiểu DevTools/extension và định dạng Netscape cookies.txt; từ chối nếu không còn cookie nào thuộc `allowed_hosts`.
5. `CrawlService`: dùng `session_for` ở bước 2, dựng header `Cookie` cho `HttpFetcher` theo host; xử lý bước 6 (invalidate + thử lại đúng một lần, S7). Bước 7 ghi `changed` của **cả hai** lần thử: `report.known` của lần đầu đã có hash mới, nên lần hai coi các trang đó là `unchanged`.
6. `needs_login` → gửi thông báo qua notification hub (dedup theo `flow_id` + thời điểm phiên chết), có link tới trang flow.
7. Admin API: `POST .../cookies` (write-only), trạng thái auth trong list/get.

## Acceptance

- [ ] Test end-to-end với HTTP server cục bộ yêu cầu cookie:
  - import cookie → crawl lấy được trang cần login, frontmatter `authenticated: true`;
  - server cục bộ hết hạn phiên giữa chừng → run dừng `AuthRequired`, flow chuyển `needs_login`, có đúng một thông báo, không có lần thử thứ ba (S7);
  - trang đổi nội dung ở lần thử đầu, trước khi phiên chết, vẫn được ghi vào wiki dù lần thử hai trả `unchanged` cho nó;
  - cookie của domain khác trong file import bị bỏ;
  - DB không chứa cookie dạng plaintext; Admin API không trả cookie (S4).
- [ ] `targeted <filter> vela-server`, `package vela-server` PASS.

## Comments

**2026-11-26 — implement-spec results.** Commit 67108b37. Gates: targeted site_auth 22 unit + 1 integration; targeted crawl 42; cookie API 2; HttpFetcher 5; package web-crawl; package vela-server. Final workspace gate scripts/agent-test.sh full: PASS (688s).
