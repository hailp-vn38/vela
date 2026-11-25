# 07 — Crawl Flow: kiểu dữ liệu, TOML, migration

Status: ready-for-agent
Type: task
Phase: C
Blocked by: 02

## Bối cảnh

Mục 5 và 9 của tài liệu thiết kế.

## Việc cần làm

1. `services/crawl/flow.rs`: `CrawlFlow`, `AuthSpec` (`None`, `Header`, `CapturedCookies`, `Form`), `VerifySpec`, phần `crawl`; deserialize từ TOML và JSON; hàm `to_crawl_spec()` sinh `web_crawl::CrawlSpec` (gồm `AuthCheck` từ `login_url`).
2. Validate theo mục 5.2: host của seed, scope, `login_url`, `verify.url` thuộc `allowed_hosts`; ghép `exclude` mặc định (S6); trần `max_pages` ≤ 1000, `max_depth` ≤ 5, `min_host_delay_ms` ≥ 1000; `header` không đi với `render = "always"`; `id` khớp `[a-z0-9-]{1,64}`; `schedule` parse được bằng crate `cron`.
3. Migration forward-only (số kế tiếp sau `0146`): `crawl_flows`, `crawl_sessions`, `crawl_pages`, `crawl_runs` theo mục 9.
4. Nạp built-in từ `crates/vela-server/builtin-crawl-flows/*.toml` lúc khởi động, theo cách `builtin-skills` đang được nạp. Thêm một flow ví dụ `auth = none` trỏ tới một site công khai, `enabled = false`.
5. Repository: list (built-in + user, user không được trùng id built-in), get, upsert (user), set enabled, delete (user).
6. Cập nhật `CONTEXT.md`: thêm **Crawl Flow**, **Site Session**, **Crawl Run** kèm `_Avoid_`.

## Acceptance

- [ ] Test validate: mỗi quy tắc ở bước 2 có một case từ chối với lỗi rõ ràng; flow hợp lệ sinh `CrawlSpec` có `exclude` mặc định.
- [ ] Test repository trên SQLite tạm: built-in xuất hiện trong list, flow user trùng id bị từ chối, enabled của built-in lưu được.
- [ ] Migration chạy sạch trên DB mới và DB hiện có.
- [ ] `targeted <filter> vela-server`, `package vela-server` PASS.

## Comments
