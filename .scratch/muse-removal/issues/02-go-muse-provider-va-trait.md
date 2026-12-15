# 02: Gỡ `MuseProvider` và hai trait `AgentTaskProvider`, `DurableMediaProvider`

Status: ready-for-agent
Type: task
Blocked by: 01

Spec: [muse-removal](../spec.md)

## Việc cần làm

- Xoá `crates/vela-server/src/providers/llm/muse/` (client, noise, proto, pool, provider, workflow, tests). Bỏ `pub(crate) mod muse;` trong `providers/llm/mod.rs`.
- `providers/llm/mod.rs`: xoá trait `AgentTaskProvider` và `DurableMediaProvider`, xoá các method mặc định `agent_task()` / `durable_media()` trên trait provider. Xoá `MUSE_TASK_KEY_PREFIX`, biến lỗi `"no Muse session"`, cùng các kiểu chỉ hai trait này dùng (`OperationState`, journal…). Kiểm tra bằng grep trước khi xoá từng kiểu.
- `providers/llm/metered.rs`: bỏ hai method chuyển tiếp.
- `providers/gateway_llm.rs`: bỏ `Backend::Muse`, `new_with_muse_transport`, tham số `muse_transport`, `fn muse()` và hai `impl` trait. Nếu `Backend` chỉ còn một biến thể thì gộp lại cho thẳng.
- `providers/factory.rs`: bỏ `PersistMuseRuntimeCredential` và trường `persist_muse_runtime_credential`.
- `providers/gateway_model_config.rs` và `gateway_model.rs`: bỏ cấu hình concurrency riêng của Muse.
- `agent_settings/provider_catalog/`: xoá `MuseCatalogOptions`, trường `muse_options` (ở `discovery.rs`, `speech.rs`, `mod.rs`), `muse_account_concurrency` (định nghĩa ở `gateway_models.rs`, dòng 51–86) và `is_muse_provider()` cùng các nhánh dùng nó (`resolved.rs` dòng 85, 91, 188, 299). Bỏ re-export `MuseCatalogOptions` ở `agent_settings/mod.rs:27`.
- Bỏ `muse_options: None` trong các test dựng `ResolvedLlmProvider`: `task_flow/tests_media.rs` (8 chỗ), `task_flow/model_gateway/tests.rs`, `providers/database_loader_gateway_tests.rs`.
- `config/validation_tests.rs:427`: đổi model `muse-all` sang model của vendor khác.
- `media_backend.rs` (tạo video): chỉ còn `provider.invoke(llm_op)`. `reconcile_submitting` trả `SubmittingReconciliation::Unreadable`. `resume_video` trả `TOOL_OUTCOME_UNKNOWN`. Bỏ `CatalogJournalBridge` nếu không còn ai dùng.
- Xoá test chỉ phục vụ Muse: `gateway_llm_gate_tests.rs` và các phần Muse trong `gateway_llm_tests.rs`, `gateway_model_config_tests.rs`, `provider_catalog/gateway_models_tests.rs`, `tools/media/video/tests/*`, `tests/provider_registry.rs`. (`app/admin/llm_gateway/tests.rs` kiểm tra vendor Muse trong llm-gateway, nên để ticket 04 sửa.)
- Sửa doc comment ví dụ "Muse Web Gateway" ở `tools/media/types/video.rs:114`.
- `Cargo.toml`: Noise/x25519 được tự viết bằng `ring` và `sha2`, không có crate riêng. Các crate mà code Muse dùng (`ring`, `sha2`, `base64`, `tokio-tungstenite`, `browser`) đều còn chỗ khác dùng. Grep lại sau khi xoá; chỉ gỡ crate nào thật sự không còn ai dùng.

## Kiểm tra

- Chạy test có chọn lọc cho `providers`, `agent_settings` và `tools::media::video`, sau đó chạy cả crate `vela-server` qua `scripts/agent-test.sh`.

## Comments
