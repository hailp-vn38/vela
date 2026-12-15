# 04: Gỡ vendor Muse khỏi crate `llm-gateway`

Status: ready-for-agent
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

## Comments
