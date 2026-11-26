# 07 — Crawl Flow: kiểu dữ liệu, TOML, migration

Status: resolved
Type: task
Phase: C
Blocked by: 02

## Bối cảnh

Mục 5 và 9 của tài liệu thiết kế.

## Việc cần làm

1. `services/crawl/flow.rs`: `CrawlFlow`, `AuthSpec` (`None`, `Header { header, scheme }`, `CapturedCookies { login_url }`, `Form`), `VerifySpec`, phần `crawl`; deserialize từ TOML và JSON; hàm `to_crawl_spec()` sinh `web_crawl::CrawlSpec` (gồm `content_selector`, và `AuthCheck.login_urls` từ `login_url` và `verify.not_redirect_to` theo mục 5.1). Flow không chứa credential.
2. Validate theo mục 5.2: host của seed, scope, `login_url`, `verify.url` thuộc `allowed_hosts`; ghép `exclude` mặc định (S6); trần `max_pages` ≤ 1000, `max_depth` ≤ 5, `min_host_delay_ms` ≥ 1000; `header` chỉ đi với `render = "never"`; `captured_cookies`/`form` phải có `login_url` hoặc `verify.not_redirect_to`; `id` khớp `[a-z0-9-]{1,64}`; `schedule` parse được bằng crate `cron`.
3. Migration forward-only `0147`: `crawl_flows`, `crawl_sessions`, `crawl_pages`, `crawl_runs` theo mục 9 (gồm `crawl_flows.credential`, `enabled_at`, `definition_json` nullable cho built-in; `crawl_sessions.sealed_jar`; `crawl_runs.status`, `queued_at`).
4. Nhúng built-in từ `crates/vela-server/builtin-crawl-flows/*.toml` bằng `include_str!` như `builtin-skills` trong `workspace_seed.rs`; parse và validate lúc khởi động. Thêm một flow ví dụ `auth = none` trỏ tới một site công khai, `enabled = false`.
5. Thêm `cron` và `chrono-tz` vào `Cargo.toml` của `vela-server` (hiện chỉ có trong `Cargo.lock` qua `orchestrator-flow`), cùng phiên bản đang có trong lock.
6. Repository: list (built-in + user, user không được trùng id built-in), get, upsert (user), set enabled (ghi `enabled_at` khi bật), delete (user).
7. Cập nhật `CONTEXT.md`: thêm **Crawl Flow**, **Site Session**, **Crawl Run** kèm `_Avoid_`.

## Acceptance

- [ ] Test validate: mỗi quy tắc ở bước 2 có một case từ chối với lỗi rõ ràng; flow hợp lệ sinh `CrawlSpec` có `exclude` mặc định.
- [ ] Test repository trên SQLite tạm: built-in xuất hiện trong list, flow user trùng id bị từ chối, enabled của built-in lưu được.
- [ ] Test: mọi flow built-in nhúng trong binary validate được.
- [ ] Migration chạy sạch trên DB mới và DB hiện có.
- [ ] `targeted <filter> vela-server`, `package vela-server` PASS.

## Comments

**2026-11-26 — implement-spec results.** Commit e120d0c1. Gates: targeted crawl::flow 7 tests, crawl::store 3 tests; package vela-server; targeted Muse test 1/1. Final workspace gate scripts/agent-test.sh full: PASS (688s).
