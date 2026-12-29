# 01: ADR 0147 và `supports_credential` trong registration

**What to build:** Ghi quyết định gộp registry thành ADR 0147, thêm test coverage registry, và chuyển câu hỏi "adapter có nhận credential không" vào `ProviderAdapterRegistration`. Sau ticket này `adapter_supports_credential` và `requires_api_key` không còn liệt kê tên adapter.

**Blocked by:** Không.

Status: resolved

Spec: [provider-adapter-registration](../spec.md)

- [x] Viết `docs/adr/0183-provider-adapters-models-and-benchmark.md`: gộp ba registry compile-time thành một, tham chiếu ADR 0043 và ADR 0076, nêu rõ không có plugin runtime.
- [x] Cập nhật định nghĩa **Provider Registry** trong `CONTEXT.md` theo ADR 0147.
- [x] Thêm test hồi quy trước khi sửa: `adapter_supports_credential` và `provider_secret_env` cho mọi adapter trong `REGISTRATIONS` (chỉ `openai` và `chillaudio_ws` trả `true`/có env).
- [x] Thêm trường `supports_credential: bool` vào `ProviderAdapterRegistration` (`providers/registry.rs`); `local`/`remote` const fn nhận tham số tương ứng hoặc có builder `with_credential()`.
- [x] Đặt `true` trong registration của `openai` và `chillaudio_ws`.
- [x] `database/security/secrets.rs::adapter_supports_credential` tra registry. Adapter không có registration (Speaker) trả `false` như hiện tại.
- [x] `ResolvedLlmProvider::requires_api_key` (`services/task_flow/agent_settings/provider_catalog/resolved.rs`) dùng `supports_credential` thay cho `self.adapter == "chillaudio_ws"`; giữ nhánh `llm_gateway`/`gateway_binding`.
- [x] `is_tts_adapter` / `is_asr_adapter` dùng `descriptor.provider_type` qua registry; giữ nhánh `provider_ref.starts_with("config:...")`.
- [x] Tạo khung test coverage trong `tests/provider_registry.rs`: duyệt mọi registration, hiện chỉ khẳng định adapter là duy nhất; các ticket sau thêm assert.
- [x] `scripts/agent-test.sh targeted provider vela-server` và `targeted secrets vela-server` qua.

## Comments

2026-11-15: Implemented in commit `03ea756b`. Focused credential and registry tests passed; `scripts/agent-test.sh check vela-server` passed. `targeted provider vela-server` first hit linker ENOSPC in parallel, then passed in 661s with shared `CARGO_TARGET_DIR` and `CARGO_BUILD_JOBS=1`. Formatting and staged whitespace checks passed.
