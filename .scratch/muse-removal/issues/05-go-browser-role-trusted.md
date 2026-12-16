# 05: Gỡ `BrowserRole::Trusted`

Status: resolved
Type: task
Blocked by: 04

Spec: [muse-removal](../spec.md)

## Việc cần làm

- `crates/browser/src/lib.rs`: bỏ biến thể `Trusted`.
- `config.rs`: bỏ trường `trusted` và mục `("trusted", …)`.
- `runtime.rs`, `policy.rs`: bỏ các nhánh `Trusted`.
- `config.example.toml:484`: bỏ khối `[browser.trusted]` đã comment. Grep `trusted` trong `config/mod.rs`, `app/startup.rs`, `lifecycle.rs` và `docker/` để chắc không còn chỗ nào đọc role này. `compose.prod.yaml` không có service `browser-muse`, không cần sửa.
- Sửa test của crate `browser`.

## Kiểm tra

- Chạy test crate `browser` và test `fetch_rendered`/news trong `vela-server`.

## Answer

- `crates/browser/src/lib.rs`: bỏ biến thể `BrowserRole::Trusted`.
- `crates/browser/src/config.rs`: bỏ trường `trusted` và mục `("trusted", …)` trong `validate`. `BrowserConfig` có `deny_unknown_fields`, nên `[browser.trusted]` giờ bị từ chối khi parse.
- `crates/browser/src/runtime.rs`, `policy.rs`: bỏ các nhánh `Trusted`.
- `crates/vela-server/src/app/startup.rs`: bỏ `browser.trusted.is_some()` trong điều kiện observe browser runtime. Nằm ngoài danh sách ticket nhưng bắt buộc vì trường đã bị xoá.
- `crates/vela-server/src/lifecycle/browser_shutdown_tests.rs`: đổi `Trusted` thành `Crawl`. Test này ở crate `vela-server`, cũng bắt buộc để compile.
- Test crate `browser`: `Trusted` thay bằng `News`/`SiteAuth`/`Crawl` tuỳ test (role không cấu hình, hoặc không cookie/host). Test duplicate endpoint đổi `[browser.trusted]` thành `[browser.news]`. Thêm `browser_config_rejects_removed_trusted_role`.
- `config.example.toml`: bỏ khối `[browser.trusted]` đã comment.
- Không đổi: `docker/`, `compose.prod.yaml` (không có tham chiếu browser trusted), `config/mod.rs` (không đọc trường này).

Test (qua `scripts/agent-test.sh`):
- `targeted removed_trusted_role browser`: đỏ trước khi sửa (`assert!(parsed.is_err())` fail), xanh sau khi sửa.
- `package browser`: PASS, 65 test.
- `targeted fetch_rendered vela-server`: PASS, 3 test.
- `targeted news vela-server`: PASS, 10 test.
- `targeted browser_shutdown vela-server`: PASS, 1 test.
- `run -- cargo check -p vela-server --all-targets`: PASS.

Chưa xác minh / để lại:
- Chưa chạy test toàn workspace (ticket không yêu cầu).
- Tài liệu vẫn nhắc `[browser.trusted]`: `docs/guides/browser-module.md:38`, `docs/reference/configuration.md:137`, `docs/operations/deployment.md:103`, `docs/chromium-browser-module-implementation-guide.md`. Thuộc ticket 08.
- Deployment có `[browser.trusted]` trong config thật sẽ lỗi parse khi khởi động. Cần ghi chú khi triển khai.
- `rustfmt --check` báo lệch ở `app/startup.rs` (khoảng dòng 367 và 440), đã có sẵn trên HEAD và không thuộc ticket này. Không sửa.

## Comments
