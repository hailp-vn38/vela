# 05 — Chuyển Muse sang `browser::shared()`

Status: resolved
Type: task
Phase: 1
Blocked by: 07

## Bối cảnh

Mục 10 và 14 của [tài liệu thiết kế](../../../docs/chromium-browser-module-implementation-guide.md). Muse đã chỉ đăng nhập bằng import cookie (`import_cookie_session`); `login_pages` và `poll_pkce_session` không còn trong code. Chỗ còn dùng browser là fallback tier 3 (`extract_wss_via_chromium`) và `SharedMusePool`. Sửa lỗi 1, 2, 3, 10 của mục 2.2 (lỗi 7 xong ở ticket 07 cùng `browser::init`/`shutdown`). Invariant R1, R8.

## Việc cần làm

1. `muse/cdp/bootstrap.rs` → `muse/browser_bootstrap.rs`, đổi tên hàm `extract_wss_via_chromium` thành tên theo vai trò (ví dụ `extract_wss_via_browser`), nhận `&dyn Browser`, role `Trusted`, dọn dẹp chỉ còn `session.close()`. Chuyển `Vec<BrowserCookie>` về map tên → giá trị ở đây (`SecretString::expose`); giữ logic gộp cookie hiện có (chỉ nhận cookie mới khi có `hatch_sess`).
2. `SharedMusePool` (`for_gateway_lease`) và `MuseOAuthDriver::new` lấy browser từ `browser::shared()`; test truyền fake qua `new_with_options` và một constructor nhận `Arc<dyn Browser>` cho driver. Xoá các nhánh `#[cfg(test)]`/`#[cfg(not(test))]` **chọn browser engine** (tìm `CdpBrowserEngine` trong `muse/pool/mod.rs`, `vendors/muse.rs`). Giữ nguyên `custom_transport` → không dùng browser. `verify_online: !cfg!(test)` không thuộc phạm vi ticket này.
3. Bỏ hằng số cổng (`HEADLESS_REFRESH_CDP_PORT`, 19222) và mọi chỗ tạo engine hay spawn Chromium.
4. `Trusted` chưa cấu hình → tier 3 báo `Unavailable` theo nhánh lỗi sẵn có, log một lần rằng fallback đang tắt.
5. Hiện chưa có test nào chạy tier 3 (test đi nhánh engine `None`). Viết test mới qua fake của ticket 02 cho `extract_wss_via_browser`: thành công (WSS, email, cookie được làm mới), `unauthorized` → `AuthInvalid`, thiếu `vmId`/`authToken` → `Transient`, cookie trả về không có `hatch_sess` → giữ cookie cũ, session luôn được đóng kể cả khi lỗi.
6. Xoá `muse/cdp/`.

## Acceptance

- [x] `grep -rn "CdpBrowserEngine\|muse::cdp\|via_chromium" crates/vela-server/src` không còn kết quả.
- [x] Mọi test Muse hiện có PASS, không sửa assertion về hành vi.
- [x] Các test tier 3 ở bước 5 PASS qua fake.
- [x] Test: `Trusted` không cấu hình → tier 3 đi nhánh lỗi, import cookie vẫn hoạt động.
- [x] Constructor production của pool và driver Muse không còn nhánh `cfg` chọn browser.
- [x] `targeted muse vela-server`, `targeted llm_gateway vela-server`, `package vela-server` PASS.

## Comments

**2026-11-26 — tích hợp vào `feat/browser-module` tại `49983eba`.** Đã chuyển Muse sang `browser::shared()`, giữ `custom_transport` không dùng browser, thêm seam inject fake cho pool/driver, xóa `muse/cdp/`. Test mới: `muse_browser_bootstrap` PASS 6/6, `muse_pool_new_with_options` PASS 1/1; `targeted muse` và `targeted llm_gateway` exit 0. `package vela-server` lần đầu exit 101 với một lỗi ngoài phạm vi ở `muse_task_subagent_receives_markdown_and_scoped_journal` (1208 pass, 1 fail, 10 ignored); chạy riêng test đó PASS 1/1, package rerun PASS (exit 0, 544s), lỗi không tái hiện. `rustfmt --check`, `git diff --check` và grep tên CDP cũ PASS.
