# 09 — Tách data plane `GatewayLeases` khỏi hub

Status: resolved
Type: task
Blocked by: 05, 08

## Bối cảnh

Mục 2 và mục 7 của tài liệu thiết kế. `LlmGatewayHub` gộp OAuth login, CRUD account/pool, quota, proactive refresh và lease. Provider chỉ cần phần lease.

## Việc cần làm

1. Tạo `services/llm_gateway/leases/` với `GatewayLeases { run, probe, pin, vendor_of, replace_records }`, sở hữu records, Account Health, cursor, quota cache cho việc chọn account và khoá single-flight refresh.
2. `LlmGatewayHub` giữ `Arc<GatewayLeases>`, gọi `replace_records` khi reload và dùng cùng khoá single-flight cho proactive refresh.
3. `ProductionProber` (`services/provider/health/production.rs`) dùng `GatewayLeases::probe`.
4. `provider_catalog/discovery.rs` dùng `vendor_of` thay cho `default_base_url_for_binding`, rồi xoá `default_base_url_for_binding`.
5. Provider và Muse pool phụ thuộc `GatewayLeases`, không phụ thuộc `LlmGatewayHub`.

## Acceptance

- [x] `providers::llm::gateway` không import `LlmGatewayHub`.
- [x] Interface công khai của `GatewayLeases` đúng 5 method trên.
- [x] Toàn bộ test gateway, Muse và `app/admin/llm_gateway/tests.rs` PASS.

## Comments

- Implemented `GatewayLeases` with the five public operations `run`, `probe`, `pin`, `vendor_of`, and `replace_records`. It owns runtime records, account health, quota cache, pool cursors, and the single-flight refresh lock. Hub reload replaces records through the shared instance; proactive refresh and calls use the same lock.
- Migrated `ProductionProber`, `LlmGatewayProvider`, Muse session pinning, provider discovery, and gateway executor to the leases data plane. Provider production code stores `Arc<GatewayLeases>`; the old `default_base_url_for_binding` method and all references were removed. Legacy Hub adapters and field access used by unit tests remain under `cfg(test)`.
- Validation through `scripts/agent-test.sh`: Gateway service tests 31 passed; health probe 1 passed; Gateway provider tests 12 passed; Muse tests 94 passed and 1 ignored; provider health/prober tests 2 passed; Admin LLM Gateway tests 1 passed; gateway executor tests 3 passed. `check vela-server`, `cargo fmt --all -- --check`, and `cargo clippy -p vela-server --all-targets -- -D warnings` passed.
- Initial compile/check and Clippy attempts exposed integration issues (test-only Hub access, stale state fields, lifetime/visibility, and unused imports); these were fixed and the targeted Gateway suite passed again after cleanup. No workspace-wide or package test suite was run.
- Final integration gates on `feat/llm-gateway-call` at `8b79d3ad`: GatewayCall 13/13, Gateway provider 16/16, Muse 94 passed/1 ignored, endpoint normalization 1/1, persisted DB endpoint 1/1, bootstrap injection 1/1, task-flow executor 3/3, vision integration 1/1; `check`, fmt, clippy, `package vela-server`, and `full` all PASS via `scripts/agent-test.sh`.
