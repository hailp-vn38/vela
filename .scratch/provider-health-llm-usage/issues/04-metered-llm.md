# 04: `MeteredLlm` và `UsageSource`

**What to build:** Decorator `MeteredLlm` bọc mọi LLM được materialize, ghi usage vào Ledger mà call site không phải sửa. Gắn `UsageSource` ở các call site chính.

**Blocked by:** 01, 03

Status: ready-for-agent

Spec: [provider-health-llm-usage](../spec.md)

- [ ] `LlmRequest` (`providers/llm/mod.rs:248`) thêm `usage_source: UsageSource`, mặc định `Other`. Sửa các constructor, `text_turn` dùng `Other`.
- [ ] `providers/llm/metered.rs`:
  - `MeteredLlm { inner, provider: ProviderRef, model: Arc<str>, ledger: LlmUsageLedger, observer: Option<Arc<dyn LlmOutcomeObserver>> }`, implement `LlmProvider` bằng cách ủy quyền mọi method;
  - `stream()`/`invoke()` bọc stream: thấy `Usage` thì giữ lại; kết thúc thì gọi `ledger.record` một lần với outcome. Stream bị drop giữa chừng (huỷ) thì không ghi failed và không gọi observer;
  - `observer` là seam cho ticket 06 (health). Ticket này để `None`.
- [ ] Hàm `classify(&LlmError) -> Option<HealthSignalKind>` đặt ở đây, theo bảng trong spec. Ticket 06 dùng lại.
- [ ] Helper `meter_llm(provider, provider_ref, model, deps)`, gọi ở `providers/loader.rs:201` và `providers/database_loader.rs:433`. `LlmRuntime` nhận provider đã bọc. Ledger được tiêm qua deps/AppState, không phải static.
- [ ] `gateway_executor.rs` không qua `dyn LlmProvider`: gọi `ledger.record` trực tiếp sau mỗi round, với source `Job` hoặc `WikiChat` tuỳ binding.
- [ ] Gán `usage_source`: voice session → `Voice`; tool memory → `Memory`; Provider Diagnostic → `Diagnostic`.
- [ ] Test:
  - `LlmProvider` giả: stream có Usage, không Usage, lỗi, bị drop giữa chừng → kiểm Ledger;
  - ủy quyền `supports_tools`, `capability_tags`, `agent_task` không đổi;
  - test loader: provider trong catalog là `MeteredLlm`.
- [ ] `scripts/agent-test.sh targeted llm vela-server`; thêm `--features qualification-providers` cho phần loader.

## Comments
