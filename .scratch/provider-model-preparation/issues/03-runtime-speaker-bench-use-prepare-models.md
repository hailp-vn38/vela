# 03: Runtime factory, Speaker và bench dùng `prepare_models`; xoá `ensure_assets()`

**What to build:** `prepare_artifacts`, `prepare_builtin_speaker` và `provider-bench` gọi `prepare_models`. Sau ticket này không còn caller nào gọi `ProviderAssetManager::ensure_assets()`, nên xoá method mặc định đó khỏi trait.

**Blocked by:** 01. Xoá `ensure_assets()` cần cả 02 đã xong.

Status: resolved

Spec: [provider-model-preparation](../spec.md)

- [x] Trước khi đổi log: tìm trong repo (`tests/`, `scripts/`, `docker/`, `docs/`) mọi chỗ đọc `provider_key` cùng event `provider_assets_*`. Ghi kết quả vào Comments. Có chỗ phụ thuộc thì dừng và báo lại.
- [x] `prepare_artifacts` (`services/provider/runtime/factory/mod.rs:111-153`): giữ kiểm tra `local_runtime_plan` trước. Gọi `prepare_models` trong `tracing::info_span!("provider_assets", provider_key = %snapshot.key)`.
  - `Ready { duration }` thành `PreparedRuntime::Local { ensure: duration }`, tăng `asset_ensures`.
  - `NotRequired` thành `RuntimeError::Configuration`.
  - Lỗi thành `RuntimeError::ArtifactsNotReady`.
  - Xoá khối log trùng.
- [x] `prepare_builtin_speaker` (`app/mod.rs:719-725`) gọi `prepare_models(speaker::local::ADAPTER_ID)`. Lỗi vẫn thành `SpeakerError::Unavailable`, boot vẫn không hỏng.
- [x] `bin/provider-bench.rs:127-136` gọi `prepare_models(factory.adapter())`, bỏ điều kiện `model_identity.is_some()`. Lỗi vẫn thành `BenchmarkErrorCategory::ModelPreparation`; `model_preparation_ms` đo như cũ. Shape JSON report không đổi.
- [x] Xoá method mặc định `ensure_assets()` khỏi trait. `grep -rn "ensure_assets()" crates/vela-server` không còn kết quả ngoài tên free function `ensure_assets_into`.
- [x] `tests/provider_materializer/`, `tests/provider_runtime_manager/` qua không đổi. `asset_ensures` trong `FactoryDiagnostics` vẫn tăng đúng một lần mỗi lần chuẩn bị model thành công.
- [x] `scripts/agent-test.sh targeted provider vela-server` qua.

## Comments

Resolved in commit `a48a707f`. Search found no test, script, Docker, or docs consumer that reads `provider_key` together with `provider_assets_*`; the factory span still carries `provider_key`. Runtime factory, Speaker, and provider-bench now use `prepare_models`, and the trait no longer exposes `ensure_assets()`. Targeted provider tests and the wrapped `cargo check --bin provider-bench` passed; scoped formatting and diff checks passed.
