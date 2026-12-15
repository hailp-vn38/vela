# 02: Crate `secrets`

Status: ready-for-agent

**What to build:** Crate `crates/secrets` chứa phần thuần của `database/security/secrets.rs` và `database/security/credentials.rs`, cùng với `SecretString` từ `config/providers.rs`. `database` và `config` re-export lại.

Xem spec: [Crate `secrets`](../spec.md#crate-secrets) và mục 7.5 bước 1 của `docs/vela-server-build-split-assessment.md`. Invariant G3.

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
