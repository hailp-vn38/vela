# 11: `orchestrator`: module `model`, `agent`, `tool`, `skill`

Status: resolved

**What to build:** Các kiểu và hợp đồng nền của orchestrator, chưa có runtime: port `ModelGateway` và kiểu message, `AgentDefinition` nhận instructions dạng chuỗi, hợp đồng `HostTool`, quét và nạp skill.

Xem spec: [D8](../spec.md#d8-gateway-mới-là-modelgateway-duy-nhất). TK §3.3 (bảng `orchestrator`, dòng "Kiểu dữ liệu" trong bề mặt), §3.4 (truyền prompt bằng chuỗi), §4.1 (`agent`, `model`, `tool`, `skill`), §4.2 (bỏ crate `llm`, prompt là chuỗi, bỏ `project_instructions`).

**Blocked by:** 01

## Nguồn

| Phần | Lấy từ `libs/orchestrator_agent_rs/src/` | Ghi chú |
|---|---|---|
| `model` | `gateway/types.rs`, `gateway/error.rs` (bỏ phần đổi lỗi của crate `llm`), `gateway/runtime.rs` (hình dạng `ProviderRuntime`), `gateway/watchdog.rs` nếu không phụ thuộc `llm` | **Không** lấy `gateway/client.rs`, `convert.rs`, `collect.rs` (dùng crate `llm`) |
| `agent` | `agent.rs` | `with_prompt_path` → `with_instructions(String)` |
| `tool` | `tool.rs` (602 dòng, phải tách) | |
| `skill` | `skill.rs` (636 dòng, phải tách) | |
| Config | `config.rs`: `RequestLimits`, phần `RuntimeConfig` thuộc agent | **Không** lấy `LlmBackend`, `LlmConfig`, `LlmProviderConfig`, `ProviderAuth`, `CustomModelExecutor` |
| Lỗi | `error.rs` | |

## Chi tiết

- `model`:
  - Trait `ModelGateway` đúng hình dạng ở spec D8. `ModelProvider { id, fingerprint }` thay `RuntimeProvider`.
  - Kiểu: `ModelRole`, `ModelMessage`, `ModelToolCall`, `ModelTool`, `ModelParams`, `ReasoningEffort`, `ModelRequest`, `ModelResponse`, `ModelUsage` (gồm `estimate`, `or_estimated`), `StreamEvent`, `StreamSink`, `GatewayError`, `strip_thinking_blocks`.
  - Không có code vendor, không dependency `llm`, `reqwest`.
- `agent`: `AgentDefinition { id, mode: AgentMode, provider_id, instructions: String, tools, skills, limits: RequestLimits, reasoning_effort, .. }`, `AgentMode`, `AgentRegistry` (validate id trùng, provider tồn tại thì kiểm ở `build()` của ticket 15). Bỏ `prompt_path` và `project_instructions`.
- `tool`: `HostTool`, `ToolDescriptor`, `ToolContext`, `ToolOutcome`, `ToolError`, `ToolEffect`, `ToolScope`, `CancelSignal`/`CancelReason`, kiểu operation dài hạn (`ToolOperation`, `ToolOperationStatus`, `ToolOperationSummary`, `OperationUpdate`, `ToolOperationHandle`), `CODE_TOOL_RETRY_LATER`. `ToolArtifacts` và `ToolCheckpoint` là capability trong `ToolContext`: khai báo trait/kiểu ở đây, cài đặt ở ticket 13/15.
- `skill`: `scan_skill_catalog`, `valid_skill_id`, `SkillDocument`, `SkillSummary`, `SkillCatalogScan`, `SkillReloadReport`. Quét thư mục skill do server đưa đường dẫn (không đọc env).
- `RequestLimits`, `ReasoningEffort`, `CallerContext` (nếu không phụ thuộc store) cũng ở đây.
- `lib.rs` re-export đúng các kiểu trong bảng "Bề mặt orchestrator mà server cần" (TK §3.3) thuộc 4 module này. Còn lại `pub(crate)`.
- Doc comment ngắn cho mỗi trait public (một hai câu, nói hợp đồng: ví dụ "chỉ trả Ok khi response đã hoàn tất").

## Test

- Chuyển test thuần kiểu của `orchestrator_agent_rs` (test inline hoặc trong `tests/m0_library_shell.rs`, `tests/m2_tools_skills.rs` phần skill scan, `gateway/tests.rs` phần không dùng crate `llm`).
- `skill`: quét thư mục có skill hợp lệ, id sai, file quá `skill_max_bytes`.
- Test của `gateway/tests.rs` dùng `ClientGateway`/crate `llm`: không chuyển (ticket 20 viết lại ở server). Ghi danh sách vào Comments.

## Acceptance

- [x] `cargo tree -p orchestrator -e normal` không có `llm`, `reqwest`.
- [x] `AgentDefinition::with_instructions("...")` dựng được agent; không còn API nào nhận đường dẫn prompt.
- [x] Không còn `project_instructions` trong crate.
- [x] `ModelUsage::estimate`, `strip_thinking_blocks` cho cùng kết quả với bản cũ (chép ca test).
- [x] `scripts/agent-test.sh package orchestrator` xanh; `scripts/check-crate-seams.sh` xanh.

## Comments

- Nguồn: `orchestrator-agent-0.7.1` trong Cargo registry. Dependency thêm: `tokio` feature `fs`, `io-util`; dev-dependency `tempfile`.
- Đã chuyển `skill_document_round_trip_and_validation`, `skill_id_rules`, `error_codes_are_stable`, `strip_thinking_handles_prefilled_and_multiple_blocks`, `model_usage_estimates_missing_fields_and_preserves_measured_tokens`. Kiểm tra parser frontmatter qua `SkillDocument` public.
- `m0_library_shell`: `at46_valid_wiring_builds_without_remote_calls`, `rejects_invalid_agents_with_codes`, `rejects_bad_tools_with_codes`, `build_inside_existing_runtime_does_not_nest_a_runtime` cần builder nên chuyển ở ticket 13/15; `fingerprint_ignores_secret_and_timeout_but_tracks_endpoint`, `rejects_invalid_llm_config_with_codes`, `secrets_are_redacted_everywhere` kiểm backend/config/secret cũ đã bỏ và phần fingerprint server thuộc ticket 20.
- `m2_tools_skills`: các test chạy turn, skill loading, reload và build cần runtime; chuyển ở ticket 13/15. `frontmatter_parsing` được bao phủ qua `skill_document_round_trip_and_validation`; `xml_escape_blocks_tag_injection` và `list_related_skips_hidden_files_and_directories` cần kiểm qua runtime ở ticket 13, không truy cập hàm nội bộ.
- Gateway tests dùng collector/client/`llm` không chuyển: `collects_text_until_done`, `truncated_or_failed_stream_discards_text`, `tool_calls_are_returned_only_after_done`, `error_after_complete_tool_call_yields_no_calls`, `malformed_tool_arguments_are_a_protocol_error`, `consecutive_tool_results_are_grouped_into_one_message`, `error_mapping_never_exposes_raw_text`, `twenty_text_fragments_stream_in_order_and_assemble`, `tool_call_ready_then_error_is_a_preview_only`, `context_overflow_is_classified_without_leaking_text`, `collect_strips_thinking_blocks_from_stream_and_final_text`, `collect_rejects_empty_or_thinking_only_completion_without_tools`, `client_gateway_delegates_to_custom_executor_with_usage_and_timeout`, `http_safety_net_outlasts_the_watchdog_total_limit`; kiểm adapter ở ticket 20. `model_params_validation_and_cache_key` và `gateway_error_class_matches_spec_table` kiểm chi tiết nội bộ; kiểm qua runtime ở ticket 13/15.
- Kiểm tra: `scripts/agent-test.sh targeted {model_contract,skill_contract,agent_contract,tool_contract} orchestrator` (chạy riêng từng lệnh), `scripts/agent-test.sh package orchestrator`, `scripts/check-crate-seams.sh` đều PASS; cargo tree normal không có `llm` hoặc `reqwest`. Không có `project_instructions` hoặc `prompt_path` trong crate.
