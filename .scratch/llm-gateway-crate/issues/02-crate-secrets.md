# 02: Crate `secrets`

Status: resolved

**What to build:** Crate `crates/secrets` chứa phần thuần của `database/security/secrets.rs` và `database/security/credentials.rs`, cùng với `SecretString` từ `config/providers.rs`. `database` và `config` re-export lại.

Xem spec: [Crate `secrets`](../spec.md#crate-secrets) và mục 7.5 bước 1 của `.scratch/llm-gateway-crate/build-split-assessment.md`. Invariant G3.

**Blocked by:** —

## Chi tiết

- Chuyển: `SecretRef`, `SecretValue`, `SecretResolveError`, `SecretResolver`, `EnvSecretResolver`, `CredentialCipher`, `credentials::metadata`/`reference`/`valid_input`, `SecretString`.
- Ở lại `vela-server`: `adapter_supports_credential`, `provider_secret_env`, `provider_secret_env_for_config`.
- Chuyển code, không đổi hành vi, trong một commit riêng.

## Acceptance

- [ ] `scripts/agent-test.sh package secrets` pass.
- [ ] `scripts/agent-test.sh package vela-server` pass.
- [ ] Khoảng 70 file đang dùng các kiểu này không phải sửa đường dẫn.

## Comments

- Quyết định (triển khai): chuyển thêm `env_key` (thành `pub`), `mcp_secret_env`, `notification_channel_secret_env` và `SecretRefError` vì đều là phần thuần, không phụ thuộc `vela-server`. Danh sách "Chuyển" của ticket không nhắc tới chúng, nhưng "phần thuần" của `secrets.rs` bao gồm chúng. Đường dẫn `database::secrets::*` không đổi nhờ re-export.
- `database::secrets` giữ 3 hàm ở lại (`adapter_supports_credential`, `provider_secret_env`, `provider_secret_env_for_config`) và `pub use ::secrets::secrets::*`. `database::credentials` là `pub use ::secrets::credentials`. `config::SecretString` là `pub use ::secrets::secrets::SecretString`.
- `SecretString` mất `pub(crate)` ở field, nên 2 chỗ dựng bằng `SecretString(...)` đổi sang `SecretString::new(...)` và `SecretString::default()` (cùng giá trị). `expose()` thành `pub`.
- Test: chuyển test `mcp_credentials_*` sang `crates/secrets/src/secrets_tests.rs`. Test `provider_credentials_*` giữ inline (`deployment_name_tests`) trong `vela-server/src/database/security/secrets.rs`: đưa ra file `_tests.rs` riêng làm guard `tests/provider_registry.rs` (`tts_adapter_names_are_confined_to_adapter_owned_sources`) quét thấy tên `chillaudio_ws`, vì guard chỉ bỏ qua `mod {}` inline dưới `#[cfg(test)]`. Thêm 3 test đặc trưng hành vi (redaction Debug, `SecretRef::parse`, từ chối tên env chữ thường) vào `secrets_tests.rs`.
- `SecretRef::as_str` cũng thành `pub`, vì `services/provider/test_credentials.rs` gọi nó.
- Số file đổi ngoài các lệnh move và manifest: chỉ 5 file trong `vela-server` (`database/security/mod.rs`, `database/security/secrets.rs`, `config/providers.rs`, `config/defaults.rs`, `providers/llm/openai/config.rs`). Không file nào khác phải sửa đường dẫn.

### Review llm-gateway-crate (theo dõi sau)

- **`SecretString` bị trùng** giữa crate `secrets` và crate `browser`. Ghi nhận như việc theo dõi sau; đợt review này không đổi.
