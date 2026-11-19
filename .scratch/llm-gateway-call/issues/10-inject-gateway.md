# 10 — Inject gateway lúc build, bỏ `SharedGatewayHub`

Status: resolved
Type: task
Blocked by: 07, 09

## Bối cảnh

Mục 7 của tài liệu thiết kế. `SharedGatewayHub::global()` mặc định là hub không DB. `app/mod.rs` gọi `set_global` sau `apply_load_plan_with_metering`; tính đúng đắn phụ thuộc vào việc provider gateway được build lười. Global còn được dùng ở `muse/pool/connect.rs`, `muse/pool/job_sessions.rs`, `task_flow/agent_settings/resolution.rs` và `gateway_executor.rs`.

## Việc cần làm

1. Thêm `ProviderBuildContext { gateway: Arc<GatewayLeases>, … }` và đổi `LlmFactory::build(&self, config, ctx)`. Có 4 impl cần đổi.
2. Tạo `GatewayLeases` trước khi load provider trong `app/mod.rs` và các đường dựng `AppState` khác (3 chỗ đang gọi `set_global`), rồi truyền vào.
3. Muse pool nhận handle lưu credential mới phát hiện thay vì gọi global.
4. `task_flow` nhận `GatewayLeases` qua state.
5. Xoá `SharedGatewayHub` và `GLOBAL_GATEWAY_HUB`.

## Acceptance

- [x] `rg SharedGatewayHub crates/vela-server/src` không còn kết quả.
- [x] Test mới: provider gateway build ở bootstrap gọi được account đã nạp từ DB mà không cần bước `set_global`.
- [x] `package vela-server` và `full` PASS.

## Comments

### 2026-11-19 — ticket #10 implementation

- Added `ProviderBuildContext` and threaded it through all four `LlmFactory` implementations, local/database provider loading, runtime materialization, AppState bootstrap, task-flow resolution/media, and Muse session cleanup. Production startup creates and reloads the gateway hub before provider materialization; managed startup and the bootstrap regression pass the same context onward.
- Muse pools now retain the context identity and credential-persistence callback. Removed `SharedGatewayHub`, `GLOBAL_GATEWAY_HUB`, global lease/persistence helpers, and all `set_global` calls. `rg -n 'SharedGatewayHub|GLOBAL_GATEWAY_HUB|global_gateway_leases|persist_global_muse_runtime_credential|set_global' crates/vela-server/src` returned no matches. `git diff --check` passed.
- Bootstrap injection regression: `scripts/agent-test.sh targeted llm_gateway_provider_diagnostic_and_orchestrator_custom_executor vela-server` — 1 passed, 0 failed, 1054 filtered. Earlier attempts exposed compile issues and an isolated-context Claude test failure; the test now uses the same database-backed hub context for Codex and Claude, and the final rerun passed.
- Focused selectors after the final context/signature changes: gateway module — 16 passed; task-flow gateway executor — 3 passed; Muse closer — 10 passed; terminal-release context regression — 1 passed; job-session cleanup — 1 passed; vision provider — 1 passed; managed runtime shutdown/materializer — 1 passed. All used `scripts/agent-test.sh targeted ... vela-server` and passed.
- `scripts/agent-test.sh check vela-server` passed (27s). `scripts/agent-test.sh run -- cargo fmt --all -- --check` passed (2s). `scripts/agent-test.sh run -- cargo clippy -p vela-server --all-targets -- -D warnings` passed (14s).
- Transient failures were corrected and rerun: initial bootstrap compile errors (loader closure syntax, closer context scope, task-flow test arity, media context visibility); then the bootstrap executor test needed explicit hub context; the first broad gateway attempt found a binary crate-path error and a Muse fixture context mismatch. Clippy initially found argument-count lint and then outdated test callsites; dependencies were grouped into context structs and fixtures were updated. Final focused selectors, check, fmt, and clippy all passed.
- Lúc ticket riêng kết thúc, `package vela-server` và workspace `full` còn NOT_RUN; cả hai đã PASS trước khi resolve ở final integration gate bên dưới.
- Final integration gates on `feat/llm-gateway-call` at `8b79d3ad`: GatewayCall 13/13, Gateway provider 16/16, Muse 94 passed/1 ignored, endpoint normalization 1/1, persisted DB endpoint 1/1, bootstrap injection 1/1, task-flow executor 3/3, vision integration 1/1; `check`, fmt, clippy, `package vela-server`, and `full` all PASS via `scripts/agent-test.sh`.
