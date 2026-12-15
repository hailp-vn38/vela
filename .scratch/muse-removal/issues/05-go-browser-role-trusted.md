# 05: Gỡ `BrowserRole::Trusted`

Status: ready-for-agent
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

## Comments
