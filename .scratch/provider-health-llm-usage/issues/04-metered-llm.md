# 04: `MeteredLlm` và `UsageSource`

**What to build:** Decorator `MeteredLlm` bọc mọi LLM được materialize, ghi usage vào Ledger mà call site không phải sửa. Gắn `UsageSource` ở các call site chính.

**Blocked by:** 01, 03

Status: resolved

Spec: [provider-health-llm-usage](../spec.md)

- [x] `LlmRequest` (`providers/llm/mod.rs:248`) thêm `usage_source: UsageSource`, mặc định `Other`. Sửa các constructor, `text_turn` dùng `Other`.
- [x] `providers/llm/metered.rs`:
  - `MeteredLlm { inner, provider: ProviderRef, model: Arc<str>, ledger: LlmUsageLedger, observer: Option<Arc<dyn LlmOutcomeObserver>> }`, implement `LlmProvider` bằng cách ủy quyền mọi method;
  - `stream()`/`invoke()` bọc stream: thấy `Usage` thì giữ lại; kết thúc thì gọi `ledger.record` một lần với outcome. Stream bị drop giữa chừng (huỷ) thì không ghi failed và không gọi observer;
  - `observer` là seam cho ticket 06 (health). Ticket này để `None`.
- [x] Hàm `classify(&LlmError) -> Option<HealthSignalKind>` đặt ở đây, theo bảng trong spec. Ticket 06 dùng lại.
- [x] Helper `meter_llm(provider, provider_ref, model, deps)`, gọi ở `providers/loader.rs:201` và `providers/database_loader.rs:433`. `LlmRuntime` nhận provider đã bọc. Ledger được tiêm qua deps/AppState, không phải static.
- [x] `gateway_executor.rs` không qua `dyn LlmProvider`: gọi `ledger.record` trực tiếp sau mỗi round, với source `Job` hoặc `WikiChat` tuỳ binding.
- [x] Gán `usage_source`: voice session → `Voice`; tool memory → `Memory`; Provider Diagnostic → `Diagnostic`.
- [x] Test:
  - `LlmProvider` giả: stream có Usage, không Usage, lỗi, bị drop giữa chừng → kiểm Ledger;
  - ủy quyền `supports_tools`, `capability_tags`, `agent_task` không đổi;
  - test loader: provider trong catalog là `MeteredLlm`.
- [x] `scripts/agent-test.sh targeted llm vela-server`; thêm `--features qualification-providers` cho phần loader.

## Comments

- Implemented `MeteredLlm` with an optional observer seam (left `None` here), streaming outcome accounting, request attribution, and direct ledger recording in `GatewayOrchestratorExecutor`. The ledger is passed explicitly as a shared `Arc` through startup, both local/database loaders, managed materialization, and `AppState`.
- `GatewayOrchestratorExecutor` is constructed only for TaskFlow Orchestrator Job runs. `ResolvedLlmProvider.source` identifies provider origin, not request binding; WikiChat Admin Ask calls the materialized `LlmRuntime` directly and tags its request `WikiChat`. Therefore executor ledger entries use `Job`.
- Validation: `scripts/agent-test.sh targeted llm vela-server` PASS; `scripts/agent-test.sh targeted metered_llm_ vela-server` PASS (7 passed, 919 filtered); `scripts/agent-test.sh targeted llm_gateway_provider_diagnostic_and_orchestrator_custom_executor vela-server` PASS (1 passed, 925 filtered); `scripts/agent-test.sh run -- cargo test --quiet -p vela-server --features qualification-providers --lib qualification_defaults_load_without_openai_configuration` PASS (1 passed, 927 filtered). A package-default feature run selected 0 tests, so it is discarded as a selector attempt; the final `--lib` feature run is the loader validation.
