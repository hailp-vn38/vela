# 02: Boot dùng `prepare_models`, lỗi boot giữ lý do, xoá ensure trong `load_local`

**What to build:** `ensure_declared_assets` gọi `prepare_models`. Lỗi chuẩn bị model làm boot trả `BootstrapError::ProviderModels`, có tên adapter và lý do. `load_local` không còn tự ensure.

**Blocked by:** 01.

Status: resolved

Spec: [provider-model-preparation](../spec.md)

- [x] Viết test trước: lỗi chuẩn bị model ở boot cho ra lỗi có tên adapter. Nếu dựng boot trong test quá nặng, tách `ensure_declared_assets_in(acquirer, models_root, config)` và test ở đó. Test phải thất bại trước khi sửa.
- [x] `ensure_declared_assets` (`app/mod.rs:399`) duyệt adapter đã dedupe và gọi `prepare_models(adapter)?`. Xoá khối log riêng ở `app/mod.rs:410-430` vì `prepare_models` đã log.
- [x] Thêm `BootstrapError::ProviderModels(#[from] ModelPreparationError)` với `#[error("provider_models_startup_failed: {0}")]`. `ensure_declared_assets` trả `ModelPreparationError` thay vì `ProviderLoadError`.
- [x] `app/mod.rs:341-344` chỉ còn map lỗi `JoinError` thành `BootstrapError::Provider`. Lỗi chuẩn bị model đi lên nguyên vẹn.
- [x] Xoá helper `ensure_assets` và ba lời gọi trong `providers/loader.rs` (`:117-122`, `:131`, `:177`, `:230`). Doc comment của `load_local` ghi điều kiện: model của mọi adapter local đã được chuẩn bị, thiếu file thì Provider Factory trả `ProviderLoadError::MissingArtifact`.
- [x] Kiểm tra cả nhánh `managed_startup` (`app/mod.rs:345-347`) vẫn chạy sau `ensure_declared_assets`.
- [x] Ghi thay đổi thông báo lỗi boot vào commit message.
- [x] `scripts/agent-test.sh targeted provider vela-server` qua. Thêm `--features qualification-providers` để chạy `qualification_defaults_load_without_openai_configuration` trong `loader.rs`.

## Comments

Resolved in commit `47784fc0`. Boot errors now retain adapter and source as `provider_models_startup_failed: provider <adapter> model preparation failed: <reason>`. `load_local` no longer ensures files. TDD red was confirmed before implementation; focused test passed 1/1, `scripts/agent-test.sh targeted provider vela-server` passed, and the qualification loader test passed 1/1 through `scripts/agent-test.sh run` with `--features qualification-providers`.
