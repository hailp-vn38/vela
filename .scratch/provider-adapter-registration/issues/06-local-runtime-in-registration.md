# 06: Kế hoạch runtime cục bộ và cấu hình do deployment sở hữu qua registration

**What to build:** `LocalAdapterRegistration` gom asset manager, planner `LocalRuntimeAdapter`, Logical Model Identity và số thread ONNX mặc định của adapter native. Trường `deployment_config` thay cho nhánh `chillaudio_ws`/`edge_tts` trong `effective_local_config`. `LocalRuntimeAdapterRegistry` bị bỏ.

**Blocked by:** 02.

Status: resolved

Spec: [provider-adapter-registration](../spec.md)

- [x] Thêm test hồi quy trước khi sửa: `local_model_identity`, `effective_local_config` (gồm ngoại lệ `vieneu` giữ `model` nếu đã có), `RuntimeConfig.onnx.threads_for` mặc định và `physical_plan` cho mọi adapter native; `effective_local_config` của `chillaudio_ws` và `edge_tts` chèn đúng khoá từ `RuntimeConfig`.
- [x] Thêm `LocalAdapterRegistration { assets, planner, model_identity, default_threads }`; trường `assets` hiện tại chuyển vào `local`. Cập nhật caller của `registry.assets(adapter)`.
- [x] Mỗi planner trong `providers/local_runtime.rs` chuyển về thư mục adapter; `LocalRuntimeAdapterRegistry` và `compiled_local_runtime_adapter_registry` bị bỏ, caller tra `registry.local(adapter)`.
- [x] `local_model_identity` và `effective_local_config` đọc từ registration. `campplus_sherpa` (Speaker, ngoài `REGISTRATIONS`) giữ giá trị riêng trong `providers/speaker/`.
- [x] Bảng thread mặc định ở `config/mod.rs:1352-1360` lấy `default_threads` từ registration; Speaker giữ giá trị trong `providers/speaker/`.
- [x] Thêm `deployment_config: Option<fn(&mut Map<String, Value>, &RuntimeConfig)>`; impl cho `chillaudio_ws` và `edge_tts`.
- [x] Nhánh `kokoro_vi_onnx` cần fingerprint G2P (`services/provider/runtime/factory/mod.rs:66`): chuyển thành dữ liệu của `local` (ví dụ `extra_executables`) hoặc ghi lý do giữ lại trong ADR 0147. Chọn một và ghi vào Comments.
- [x] Test coverage registry: adapter có Provider Asset Declaration thì có `local`, và `local.model_identity` khớp một declaration của nó.
- [x] `scripts/agent-test.sh targeted provider vela-server` qua; `tests/provider_assets.rs`, `tests/provider_load_plan.rs`, `tests/provider_runtime_manager/` không đổi.

## Comments

2026-11-15: Implemented in commit `84357161`. Focused native registration/planner, deployment/VieNeu, and qualification registry tests passed (1 each); broad `targeted provider` exited PASS, though its final two summaries had 0 matching tests. Formatter and staged whitespace checks passed. Kokoro G2P fingerprint is represented by `extra_executables` on local registration and documented in ADR 0147.
