# 02: Gỡ `MuseProvider` và hai trait `AgentTaskProvider`, `DurableMediaProvider`

Status: resolved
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

## Answer

Đã làm:

- Xoá `providers/llm/muse/` và `providers/llm/agent_task_files.rs` (chỉ Muse dùng). Bỏ `pub(crate) mod muse`.
- `providers/llm/mod.rs`: bỏ `AgentTaskProvider`, `DurableMediaProvider`, `OperationJournal`, `OperationState`, `AgentTurn*`, `AgentOutputKind`, `AgentFile`, `AgentTaskError` (kể cả `"no Muse session"`), `MUSE_TASK_KEY_PREFIX`, và `agent_task()` / `durable_media()` trên `LlmProvider`.
- `metered.rs`: bỏ hai method chuyển tiếp.
- `gateway_llm.rs`: bỏ `Backend`, `new_with_muse_transport`, `muse()`, `ensure_served` và catalog field; `GatewayLlmProvider` giữ thẳng `Gateway`; bỏ hai impl trait Muse.
- `factory.rs`: bỏ `PersistMuseRuntimeCredential` và trường `persist_muse_runtime_credential`.
- `providers/mod.rs`: bỏ re-export `DurableMediaProvider`, `OperationJournal`, `OperationState`.
- `gateway_model_config.rs`, `gateway_model.rs`: bỏ `account_concurrency`.
- `provider_catalog/`: bỏ `MuseCatalogOptions`, `muse_options`, `muse_account_concurrency`, `is_muse_provider()` và các nhánh Muse trong `resolved.rs` (`video_constraints`, `resolved_limits`); bỏ re-export ở `agent_settings/mod.rs`.
- `media_backend.rs`: tạo video chỉ còn `provider.invoke`; `reconcile_submitting` trả `Unreadable`; `resume_video` trả `TOOL_OUTCOME_UNKNOWN`; bỏ `CatalogJournalBridge`.
- `tools/media/types/video.rs`: doc example đổi sang nhãn trung tính.
- Test: xoá `muse_options: None` ở mọi nơi dựng `ResolvedLlmProvider` (kể cả `tests_providers.rs`, không có trong danh sách ticket nhưng bắt buộc vì field bị xoá); `config/validation_tests.rs` đổi `muse-all` sang `gpt-5.3-codex`; `tests/provider_registry.rs` bỏ assert `llm_factory("muse")`; `gateway_models_tests.rs` xoá 2 test Muse; `gateway_llm_tests.rs` xoá test Muse và viết lại test vendor-lock bằng tài khoản Anthropic OAuth (cookie import chỉ Muse dùng); `gateway_llm_gate_tests.rs` xoá test G5 Muse, giữ G5/G6 facade; `tests_providers.rs` thay test Muse bằng `multi_part_video_output_becomes_one_clip_per_part` (trung tính, giữ phần ghép nhiều clip); fixture của `tools/media/video/tests/*` đổi nhãn Muse sang trung tính (không có test nào chỉ phục vụ Muse trong thư mục này).
- `Cargo.toml` không đổi: `ring`, `sha2`, `base64`, `tokio-tungstenite`, `browser` còn được dùng ở chỗ khác trong vela-server.

Lệnh test đã chạy (qua `scripts/agent-test.sh`):

- `check vela-server`: PASS (37s).
- `targeted gateway_llm vela-server`: PASS, 6 lib tests.
- `targeted providers vela-server`: PASS (305s).
- `targeted agent_settings vela-server`: PASS (1s). Script chỉ in 2 dòng kết quả cuối, nên số test không hiện.
- `targeted tools::media::video vela-server`: PASS, 20 lib tests.
- `package vela-server`: PASS (529s), exit 0.

Chưa xác minh hoặc chưa làm:

- Không kiểm tra số warning của build test sau thay đổi. Baseline có warning `unused imports` (`forget_job_session`, ...) từ phần Muse đã xoá.
- `gateway_model_config.rs` vẫn giữ `vendor_default_timeout_profile` (profile agentic mặc định của Muse) và `GatewayVendor::Muse`, vì `database/llm_gateway_migration/legacy.rs` còn gọi hàm này. Để ticket 04 xử lý.
- Còn ngoài ticket này: `hub.persist_muse_runtime_credential` (llm-gateway) không còn caller trong vela-server; `LlmOperation::VideoGeneration.continuation_key` không còn provider nào đọc; `services/task_flow/tests.rs` (`stored_muse_settings_...`, ticket 01); `app/admin/llm_gateway/tests.rs` và `database/llm_gateway_migration/*` (ticket 04); `database/muse_removal_tests.rs` (ticket 03).
- `llm/mod.rs` (505 dòng), `media_backend.rs` (596), `tests_providers.rs` (560) vẫn trên 400 dòng như trước; không tách vì nằm ngoài ticket.
- Khác với mô tả ticket: giữ `gateway_llm_gate_tests.rs` (2 test không-Muse) thay vì xoá cả file; `tests_media.rs` có 9 chỗ `muse_options` (ticket ghi 8); ticket ghi `resolved.rs` dòng 188 là `is_muse_provider()`, nhưng dòng đó không dùng nó.

## Comments
