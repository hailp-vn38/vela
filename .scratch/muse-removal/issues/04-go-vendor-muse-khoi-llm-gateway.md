# 04: Gỡ vendor Muse khỏi crate `llm-gateway`

Status: resolved
Type: task
Blocked by: 02, 03

Spec: [muse-removal](../spec.md)

## Việc cần làm

- Xoá `crates/llm-gateway/src/vendors/muse/` và `pub mod muse;` cùng lệnh đăng ký `MuseOAuthDriver` trong `vendors/mod.rs`.
- `types.rs`: bỏ `GatewayVendor::Muse` và mọi nhánh match (tên, URL, `OAuthLoginMode::CookiePaste`, parse `"muse"`, catalog `muse-chat`/`muse-all`/`muse-image`/`muse-video`). Nếu `CookiePaste` không còn vendor nào dùng thì xoá luôn.
- `model_ref.rs`: bỏ prefix `"mu"`. `wire/mod.rs`: bỏ nhánh `Muse => None`.
- `catalog/validate.rs`: bỏ option `account_concurrency`. Nếu không còn option nào thì xem `options_json` có còn cần không, nhưng giữ cột DB. Sửa doc comment ở `catalog/view.rs:36` ("Only Muse reads `account_concurrency`").
- `hub/runtime_credentials.rs`: xoá `persist_muse_runtime_credential`.
- `vendors/fake.rs`: bỏ nhánh Muse.
- Test: xoá `tests/muse_runtime.rs` và dòng `mod muse_runtime;` trong `tests/mod.rs`, phần Muse trong `tests/oauth.rs`, `tests/models.rs`, `tests/model_ref.rs`, `tests/fixtures.rs`, `wire/tests/status.rs`.
- `Cargo.toml`: bỏ dependency `browser` (kể cả dev-dependency `test-support`) và các crate chỉ Muse dùng (`base64`, `reqwest` header cookie…). Grep trước khi bỏ.
- `vela-server/src/database/llm_gateway_migration/legacy.rs`: bỏ `MUSE_TAGS` và các nhánh Muse. Dòng legacy có vendor `muse` thì bỏ qua. Sửa comment ở `legacy_row.rs:52`. Sửa test `llm_gateway_migration/tests/` (`fixtures.rs`, `rows.rs`): dòng legacy `muse` giờ bị bỏ qua.
- Sửa test vela-server còn dùng vendor/model Muse: `app/admin/llm_gateway/tests.rs`, `database/backup/tests/llm_gateway_models.rs`.

## Kiểm tra

- Chạy test crate `llm-gateway` rồi `vela-server` bằng `scripts/agent-test.sh`.

## Answer

- llm-gateway: xoá `vendors/muse/` (9 test) và `tests/muse_runtime.rs`. Bỏ `GatewayVendor::Muse` (enum, `ALL`, tên, URL, login mode, parse, preset, prefix `mu`, nhánh wire) và `OAuthLoginMode::CookiePaste`.
- Xoá luôn chuỗi chỉ CookiePaste dùng: `hub::import_cookie_account`, `ImportCookieAccountRequest`, `import_cookie_session` (trait và fake), `MAX_PASTED_COOKIES_BYTES`, và route `POST /llm-gateway/accounts/cookie-import` cùng handler trong vela-server (route này không có trong danh sách ticket, nhưng không còn vendor nào dùng).
- `hub/runtime_credentials.rs`: xoá `persist_muse_runtime_credential`.
- `catalog/validate.rs`: bỏ `account_concurrency`. `options_json` chỉ nhận object rỗng `{}`. Giữ cột DB và trường `options`. Sửa doc comment ở `catalog/view.rs`.
- `Cargo.toml`: bỏ `browser` (kể cả dev-dependency). `base64` và các crate khác còn được dùng ngoài Muse nên giữ. `Cargo.lock` đổi theo. `tests/invariants.rs` (G3) bỏ `browser` khỏi allow-list.
- vela-server `providers/gateway_model_config.rs`: bỏ `vendor_default_timeout_profile` và nhánh Muse. `default_timeout_profile` trả `Standard`, như mọi vendor còn lại.
- vela-server `legacy.rs`: bỏ `MUSE_TAGS`, các nhánh Muse và `account_concurrency`. Dòng legacy `muse` được bỏ qua bằng đường skip có sẵn, vì `pool:muse` không còn parse được. `legacy_row.rs`: sửa comment. `account_concurrency` vẫn được parse, có `allow(dead_code)`.
- Test: `rows.rs` thêm `legacy_muse_row_is_skipped`, test duplicate dùng Gemini, bỏ test timeout agentic của Muse. `runs.rs`: `models_created` 3 → 2. `app/admin/llm_gateway/tests.rs`: bỏ bước Muse và cookie, đếm vendor 5 → 4. `backup/tests/llm_gateway_models.rs`: model Muse đổi sang Copilot với `{}`. `gateway_model_config_tests.rs`: bỏ phần Muse. llm-gateway: `tests/models.rs`, `model_ref.rs`, `wire/tests/status.rs`, `tests/oauth.rs`, `tests/mod.rs`.

Lệnh test:
- `targeted legacy_muse_row_is_skipped vela-server`: trước khi sửa code, FAIL (panic `rows.rs:21`), đúng như mong đợi.
- `package llm-gateway`: trước 78 pass, sau 68 pass, exit 0 (giảm 10 test của Muse đã xoá).
- `targeted llm_gateway vela-server`: lần đầu có 1 FAIL (`g4_migration_is_idempotent`, sửa thành `models_created` = 2). Lần hai: 21 pass.
- `targeted profile_resolve vela-server`: 3 pass.
- `package vela-server`: PASS, exit 0 (701s).

Chưa xác minh và ghi chú:
- Admin-web còn gọi `importCookieAccount` (`api/llm-gateway.ts`) tới route đã xoá. Ticket 06 cần xoá client này cùng UI cookie.
- Chữ "muse" còn trong `llm_gateway_migration/tests/fixtures.rs` và `rows.rs` (`legacy_muse_row_is_skipped`) là có chủ đích: dữ liệu legacy để kiểm tra việc bỏ qua. Ticket 09 cần ngoại lệ hoặc đổi tên. CHECK `'muse'` trong `llm-gateway/src/tests/fixtures.rs` giữ theo spec.
- Không đụng: `LlmOperation::VideoGeneration.continuation_key`, `OLD_DEFAULT_PROMPTS`, `spawn_job_session_reaper` (ngoài ticket). `services/task_flow/tests.rs:653` (test hồi quy của ticket 01) và `database/muse_removal_tests.rs` (ticket 03).
- `options_json` vẫn là trường và cột, nay luôn rỗng, có thể dọn ở đợt sau. `adapter_for` vẫn trả `Option`, hiện mọi vendor đều `Some`.
- `types.rs` (hơn 1300 dòng) và một số file khác đã vượt 400 dòng từ trước. Ticket chỉ xoá code nên không tách file.
- Chưa chạy clippy, chưa chạy admin-web.

## Comments
