# 05 — Chuyển Muse sang `browser::shared()`

Status: ready-for-agent
Type: task
Phase: 1
Blocked by: 07

## Bối cảnh

Mục 10 và 14 của [tài liệu thiết kế](../../../docs/chromium-browser-module-implementation-guide.md). Muse đã chỉ đăng nhập bằng import cookie (`import_cookie_session`); `login_pages` và `poll_pkce_session` không còn trong code. Chỗ còn dùng browser là fallback tier 3 (`extract_wss_via_chromium`) và `SharedMusePool`. Sửa lỗi 1, 2, 3, 7, 10 của mục 2.2. Invariant R1, R8.

## Việc cần làm

1. `muse/cdp/bootstrap.rs` → `muse/browser_bootstrap.rs`, đổi tên hàm `extract_wss_via_chromium` thành tên theo vai trò (ví dụ `extract_wss_via_browser`), nhận `&dyn Browser`, role `Trusted`, dọn dẹp chỉ còn `session.close()`.
2. `SharedMusePool` và `MuseOAuthDriver` dùng `browser::shared()`; fake truyền qua constructor. Xoá các nhánh `#[cfg(test)]` trong constructor production (tìm bằng grep `CdpBrowserEngine` và `cfg(test)` trong `muse/pool/mod.rs`, `vendors/muse.rs`).
3. Bỏ hằng số cổng (`HEADLESS_REFRESH_CDP_PORT`, 19222) và mọi chỗ tạo engine hay spawn Chromium.
4. `Trusted` chưa cấu hình → tier 3 báo `Unavailable` theo nhánh lỗi sẵn có, log một lần rằng fallback đang tắt.
5. Chuyển fake trong `services/llm_gateway/tests.rs` sang fake của ticket 02, giữ nguyên các kịch bản.
6. Xoá `muse/cdp/`.
7. `browser::init` gọi trong trình tự startup (ADR 0158); `BrowserRuntime::shutdown` gọi từ `RuntimeLifecycle::shutdown`.

## Acceptance

- [ ] `grep -rn "CdpBrowserEngine\|muse::cdp\|via_chromium" crates/vela-server/src` không còn kết quả.
- [ ] Mọi test Muse hiện có PASS qua fake mới, không sửa assertion về hành vi.
- [ ] Test: `Trusted` không cấu hình → tier 3 đi nhánh lỗi, import cookie vẫn hoạt động.
- [ ] Không còn `#[cfg(test)]` trong constructor của pool và driver Muse.
- [ ] `targeted muse vela-server`, `targeted llm_gateway vela-server`, `package vela-server` PASS.

## Comments
