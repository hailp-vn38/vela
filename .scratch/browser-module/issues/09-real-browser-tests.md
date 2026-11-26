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
