# 09 — Test với endpoint thật

Status: ready-for-human
Type: task
Phase: 2
Blocked by: 06, 08

## Bối cảnh

Mục 11 và 14.2 của [tài liệu thiết kế](../../../docs/chromium-browser-module-implementation-guide.md). Lỗi 9: chưa có test nào chạy browser thật. Endpoint là obscura.

## Việc cần làm

1. Test tích hợp trong `crates/vela-server/tests/` chạy khi đặt `BROWSER_TEST_ENDPOINT`. Đã đặt mà endpoint lỗi → fail, không skip. Không đặt → in một dòng lý do và PASS.
2. HTTP server cục bộ trong test phục vụ: trang tĩnh, trang chỉ render bằng JS, redirect, 404, trang đặt cookie, trang nặng ảnh. Endpoint chạy trong container phải gọi được server test: dùng `--allow-private-network` **chỉ** cho container test, hoặc chạy server test ở địa chỉ obscura cho phép; ghi rõ cách làm.
3. Kiểm: load và status, `final_url`, cookie, cô lập cookie giữa hai session, chặn resource, `Busy`, mất kết nối rồi phục hồi. Mất kết nối giả lập bằng TCP proxy trong test đặt giữa runtime và endpoint (cắt proxy rồi mở lại), để test không phải tự restart container.
4. Ghi cách chạy vào `docs/testing/`; đề xuất đưa biến này vào quy trình kiểm định.

## Acceptance

- [ ] Bộ test PASS với obscura trong container của ticket 08 (ghi phiên bản).
- [x] Không đặt biến → `package vela-server` vẫn PASS.
- [ ] Case nào obscura không hỗ trợ được ghi rõ và khớp với mục 14.6.

## Comments

**2026-11-25 — harness opt-in được thêm.** Commit `e1bb4a78` thêm hai integration binary, TCP proxy cắt/khôi phục kết nối, HTTP fixture và hướng dẫn tại `docs/testing/07-browser.md`. `targeted real_browser_endpoint_contract` và `targeted real_browser_site_auth_blocks_external_host` PASS khi `BROWSER_TEST_ENDPOINT` không được đặt. `targeted browser` PASS; `package vela-server` PASS exit 0/1785s; `full` PASS exit 0/2195s; format và `git diff --check` PASS. Giữ hai acceptance cần chạy với obscura ở trạng thái pending; chưa có phiên bản endpoint để ghi nhận.

**2026-11-27 — chạy với obscura thật (v0.2.7, image `docker/browser.Dockerfile`, Docker Desktop arm64).** Tính trên `bc44be62`, chưa commit.

- Instance test riêng `--allow-private-network` (port 9230), `BROWSER_TEST_HTTP_HOST=host.docker.internal`. Instance mặc định chặn private network nên `Page.navigate` lỗi, đúng như `docs/testing/07-browser.md`.
- Lỗi 1 (đã sửa): obscura không có domain `Schema` (`-32601 Unknown domain: Schema`), `probe_capabilities` trả toàn `false` → `Fetch` không bao giờ bật, chặn resource và chặn host của SiteAuth bị tắt im lặng. Giờ thiếu `Schema` thì thử từng tính năng; `Page.setLifecycleEventsEnabled` lỗi không còn làm hỏng session. Test `connected_browser_tries_features_when_schema_domain_is_missing` fail trước fix.
- Lỗi 2 (đã sửa): obscura tự attach một session khi `Target.createTarget` (báo `Target.attachedToTarget` trước response). `attachToTarget` thêm lần nữa tạo session thứ hai, và obscura gửi sự kiện của điều hướng do trang gây ra (`Fetch.requestPaused`, `frameNavigated`) ngẫu nhiên tới một trong hai. Session nghe nhầm thì request bị pause mãi, trang treo, SiteAuth không thấy vi phạm host. `CdpConnection` giờ ghi session auto-attach theo target và session dùng lại nó; engine không auto-attach vẫn `attachToTarget`. Test `browser_session_uses_the_session_the_engine_auto_attached` fail trước fix.
- `real_browser_site_auth_blocks_external_host`: PASS.
- `real_browser_endpoint_contract`: static, JS, redirect, 404, cookie, cô lập cookie PASS; **chặn ảnh FAIL** (`image_requests == 1`). Obscura v0.2.7 vẫn tải subresource dù đã `Fetch.failRequest` (probe CDP độc lập cho cùng kết quả); `Network.setBlockedURLs` theo URL thì có tác dụng. Giới hạn engine, cần bổ sung vào mục 14.6.
- Gate: `targeted browser` PASS, `package vela-server` PASS (738s). Clippy `-D warnings` của nhánh còn lỗi có sẵn ở code crawl (`web-crawl/src/http.rs` collapsible_if; `too_many_arguments` ở `publish.rs`, `service.rs`, `store.rs`; `result_large_err` ở `app/admin/crawl.rs`; redundant closure ở `site_auth/cookies.rs`; lỗi trong test crawl), không thuộc file browser.
