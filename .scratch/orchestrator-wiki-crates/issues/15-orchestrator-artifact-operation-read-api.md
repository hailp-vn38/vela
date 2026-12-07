# 15: `orchestrator`: artifact, operation, đọc session và bề mặt public phần agent

Status: resolved

**What to build:** Artifact store local, operation dài hạn, API đọc session/run, `subscribe`/`snapshot`, `agents().reconfigure`, `skills().reload`. Khóa bề mặt public phần agent bằng test biên dịch.

Xem spec: [D7](../spec.md#d7-khôi-phục-muse-job-session-từ-operation), [D10](../spec.md#d10-đổi-agent-và-skill-khi-đang-chạy), [Interface đích](../spec.md#interface-đích). TK §3.3 ("Interface server thấy", "Bề mặt orchestrator mà server cần", "Bỏ khỏi bề mặt").

**Blocked by:** 14

## Nguồn (`libs/orchestrator_agent_rs/src/`)

| Phần | File |
|---|---|
| Artifact | `artifact/*`, `store/artifact.rs`, `orchestrator/artifacts.rs` |
| Operation | `store/tool_operation.rs`, `store/tool_checkpoint.rs`, `tool.rs` (phần handle) |
| Đọc | `orchestrator/{query,observe,session}.rs`, `store/{query,observe,transcript}.rs`, `types.rs` |
| Reconfigure, reload | `orchestrator/mod.rs::reconfigure`, `reload_skills` |

## Chi tiết

- Handle (TK §3.3):
  - `sessions()`: `create`, `create_with_policy`, `get`, `list`, `search`, `list_runs`, `get_run`, `list_turns`, `search_history`, `delete`, `archive`, `mark_remote_deleted`, `submit*`, `result`, `history`, `resume_waiting`, `waiting_descendant`, `cancel`. Kiểu: `RunSummary`, `RunStatus`, `SessionSummary`, `Page`, `PageRequest`, `SubmitOptions`, `CallerContext`, `AgentResult`, …
  - `operations()`: `list`, `update(OperationUpdate)`, `sweep_stale`. Kiểu `ToolOperation`, `ToolOperationStatus`, `ToolOperationSummary`.
  - `artifacts()`: `put(ArtifactInput)`, `list`, `list_family`, `open`, `open_family`, `backup_to`. Kiểu `ArtifactInput`, `ArtifactRef`, `ArtifactRole`, `ArtifactDownload`, `ArtifactReader`, `MAX_SUBMIT_ARTIFACTS`.
  - `skills()`: `scan`, `reload` (D10), `get(id) -> SkillDocument`.
  - `agents()`: `ids`, `definitions`, `reconfigure(Vec<AgentDefinition>)` (D10: đọc lại `gateway.providers()`).
  - `subscribe()`, `snapshot()`, `shutdown()`.
- `build()` kiểm tra: mọi `AgentDefinition.provider_id` có trong `gateway.providers()`; mọi tool agent khai báo có trong `host_tools` (hoặc là tool nội bộ như `subagent`). Sai → lỗi cấu hình có tên agent/tool.
- `ToolContext` cài đặt capability `artifacts().put/open` và `checkpoint().current/commit`.
- Bỏ khỏi bề mặt: `LlmBackend`, `LlmProviderConfig`, `ProviderAuth`, `CustomModelExecutor`, `SecretString` (server có `SecretString` riêng ở `config`), `with_provider_runtime`, `register_tool` từng cái (thay bằng `.host_tools(Vec<..>)`).
- `crates/orchestrator/tests/public_api.rs`: dùng mọi kiểu trong bảng TK §3.3 phần agent và các handle trên. Chỉ cần biên dịch và chạy một luồng ngắn với `ScriptedGateway`. Ticket 19 bổ sung phần Task vào cùng file.
- Rà `lib.rs`: thứ gì không có trong bảng TK §3.3 + D7 + D10 thì `pub(crate)`. Ghi danh sách export cuối cùng vào Comments.

## Test

- Chuyển `tests/m6_observation.rs` (26), `tests/m7_artifacts.rs` (13), `tests/read_api.rs`, `tests/m0_library_shell.rs` (phần còn lại), `tests/provider_runtime.rs` (4, viết lại trên `ModelGateway`), `src/artifact/tests.rs`, `src/orchestrator/tests.rs`.
- Thêm `reconfigure_picks_up_new_gateway_provider`: gateway giả đổi danh sách `providers()`, `agents().reconfigure` với agent trỏ provider mới → submit chạy được.
- Thêm `build_rejects_unknown_provider` và `build_rejects_unknown_tool`.

## Acceptance

- [x] Test m6, m7, read_api, m0, provider_runtime có mặt và xanh (trừ test có lý do bỏ trong Comments).
- [x] `public_api.rs` biên dịch và xanh.
- [x] `scripts/agent-test.sh package orchestrator` xanh.

## Comments

### Kết quả (nhánh `worktree-agent-a582fb334e7e04905`)

- Nền: nhánh tích hợp `feat/orchestrator-wiki-crates-orchestrator` (11-14). Phần artifact (store, `artifact/`, `tool_checkpoint`) đã có sẵn; ticket này nối bề mặt, không viết lại.
- Handle mới trong `run/`: `sessions()` (thêm `list`, `search`, `get`, `list_runs`, `get_run`, `list_turns`, `search_history`, `delete`, `archive`, `mark_remote_deleted`, `submit_with_options`, `submit_with_artifacts[_and_options]`; `result` có thêm `artifact_preview`), `operations()` (`list`, `update(operation_id, OperationUpdate)`, `sweep_stale`), `artifacts()` (`put`, `list`, `list_family`, `list_all_families`, `open`, `open_family`, `backup_to`), `skills()` (`scan`, `reload`, `get`), `agents()` (`ids`, `definitions`, `reconfigure`), `subscribe`, `snapshot`, `snapshot_refresh_interval`.
- Engine đổi để hỗ trợ bề mặt:
  - `AgentRegistry` dùng chung giữa các clone, `replace` validate rồi đổi (lỗi thì giữ bản cũ); `reconfigure` đọc lại `gateway.providers()`. Run đang chạy giữ `AgentDefinition` đã resolve lúc bắt đầu.
  - `SkillHandle`: supervisor ghim catalog skill cho từng run (`pinned()`), `skills().reload()` chỉ ảnh hưởng run bắt đầu sau đó.
  - Budget: `SubmitOptions`/`RunBudget` được áp dụng. Worker tính `run/turn/budget.rs` (wrap-up từ 80%, text-only khi cạn, mã `BUDGET_EXHAUSTED`); supervisor `enforce_budgets` hủy cả family quá `deadline + reserve`.
  - Event: thêm `message.committed` (tool-call và final), `tool.completed/failed` mang `output`, `result`, `error_code`, `step.ended` mang `usage` hoặc `error_code`. Commit final lỗi thì run `failed/INTERNAL` thay vì kẹt `running`.
  - `build()` dọn file artifact mồ côi dưới owner lock (`sweep_configured_orphans`); `Supervisor::start` chờ lượt sweep đầu xong rồi `build` mới trả về.
  - Bọc `settle_sql` quanh các lời gọi store của worker, supervisor và `result` để đồng hồ tokio bị pause không vượt qua luồng SQLite (cần cho các test budget).
  - Nhỏ: `host_tools()` cộng dồn (gọi nhiều lần được); `OrchestratorConfig: Clone`; trait tool-side `ArtifactReader::read_all()` có sẵn mặc định; hook test `OrchestratorBuilder::{feed_fault, artifact_fault}` và `test_support::{FeedFault, ArtifactFault}` (feature `test-support`); `store::DB_FILE`.
- Test chuyển hoặc thêm (tên hàm giữ nguyên nếu là bản cũ): `m6_observation` 25/26, `m7_artifacts` 13/13, `read_api` 2/2, `m0_library_shell` (at46, invalid agents, bad tools, build trong runtime có sẵn) + `build_rejects_unknown_provider`, `build_rejects_unknown_tool`, `provider_runtime` 3 test viết lại trên `ModelGateway`, `at18`, `live_reconfigure_updates_provider_model_steps_and_prompt`, `reconfigure_picks_up_new_gateway_provider` (cùng `SwitchGateway` đổi `providers()`), `reload_skills_*`, `active_run_keeps_pinned_skill_snapshot_across_reload`, `startup_tolerates_unknown_and_duplicate_skill_configuration`, `delete_session*` (2), budget m3 (3), m4 (2), m5 (2 + hai test fault job), `public_api.rs`.
- Test bỏ, lý do:
  - `st11_configured_secrets_never_reach_events_even_when_split_across_deltas` (m6): orchestrator không còn nhận secret; khử secret vẫn được `feed_filters_families_and_redacts_secrets` và `delta_filter_redacts_secret_split_across_fragments` bao.
  - m0: `fingerprint_ignores_secret_and_timeout_but_tracks_endpoint`, `rejects_invalid_llm_config_with_codes`, `secrets_are_redacted_everywhere` (không còn `LlmConfig`/`SecretString`, fingerprint do gateway báo); các case `PromptPathInvalid` (prompt là chuỗi).
  - `provider_runtime`: `rejects_provider_alias_declared_by_both_sources` (builder chỉ nhận một gateway) và `ProviderRuntimeConflict`.
  - `src/orchestrator/tests.rs` (`embedded_base_is_valid_and_versioned`, `base_version_rejects_malformed`): không có hàm `parse_base_version` nữa, version chỉ là dòng chú thích đầu `base_instructions.md`. `src/artifact/tests.rs` đã có sẵn trong nhánh.
  - File live provider (`m*_live_provider.rs`, ...) vẫn không chuyển (gọi provider thật).
- Chỗ lệch so với ticket:
  - `artifacts().put` nhận `(caller, session_id, turn_id, input)`: artifact luôn gắn với một turn có sẵn của session (store yêu cầu `session_id`/`turn_id`). Đường nhập file cùng lúc với turn mới là `sessions().submit_with_artifacts*` (giữ `MAX_SUBMIT_ARTIFACTS = 4`).
  - `operations().update` nhận thêm `operation_id`; `mark_remote_deleted` nằm ở `sessions()` theo ticket (không ở `operations()`).
  - Giữ public ngoài bảng TK §3.3 vì test m5 và Admin cần: `OperatorContext`, `VerifiedToolResolution`, `WaitingDescendant`, `Orchestrator::resolve_interrupted_invocation`, `Sessions::{cancel, resume_waiting, waiting_descendant}`. Các kiểu snapshot/query (`FamilySnapshot`, `RunSummary`, ...) là đầu ra của handle nên public.
  - Test m6: `st14` đổi vế sắp xếp: `tool.started` phát khi từng call bắt đầu chạy (sau `message.committed` với `tool_call_count = 2`), không phát hàng loạt ngay sau commit như bản cũ. `message.committed` chưa mang `step_id` (id step chỉ có trong `model_call`). `submit` phát thêm `session.changed` (đã có từ ticket 13); test lọc theo `reason`.
  - Skill không có trong catalog mà agent khai báo: không bị cắt khỏi `AgentDefinition` lúc build (bản cũ cắt); chỉ giao của `allowed_skills` với catalog lúc chạy mới có hiệu lực, model không thấy skill thiếu.
- Test không ổn định đã gặp và đã sửa: `crash_window_claim_without_spawn_is_rescheduled_in_live_process` (m1) rớt một lần khi chạy cả package: lượt sweep khởi động của supervisor có thể chạy sau `submit`; sửa bằng cách `build` chờ lượt sweep đầu. `two_hour_random_fault_job` (m5) rớt một lần vì `result` gọi preview artifact ngoài `settle_sql` dưới đồng hồ pause; đã bọc.
- Dependency: không thêm.
- Còn lại, không thuộc ticket: cảnh báo `unused_imports` của `store/admission`, `store/run`, `store/mod.rs` (còn từ lúc tách file ở 12) và vài hằng/hàm chưa dùng (`cache_key`, `SkillManager::contains`, `RUN_STARTED`, `STEP_STARTED`, `STEP_ENDED`, `TEXT_DELTA`, `TOOL_STARTED`, `is_run_terminal`, `CODE_SHUTTING_DOWN`, `run_steps`, `check_scope`, `RunRecord.status`). Không xóa.
- Danh sách export cuối của `lib.rs`:
  - Model: `pub use model::*` (`ModelGateway`, `ModelProvider`, `ModelRequest`, `ModelResponse`, `ModelMessage`, `ModelRole`, `ModelToolCall`, `ModelTool`, `ModelParams`, `ModelUsage`, `ReasoningEffort`, `StreamEvent`, `StreamSink`, `GatewayError`, `strip_thinking_blocks`).
  - Lỗi/config: `ConfigReason`, `ErrorCode`, `OrchestratorError`, `RequestLimits`, `RuntimeConfig`, `OrchestratorConfig`.
  - Agent: `AgentDefinition`, `AgentMode` (`AgentRegistry` là `pub(crate)`).
  - Skill: `SkillCatalogScan`, `SkillDocument`, `SkillDocumentError`, `SkillReloadReport`, `SkillSummary`, `scan_skill_catalog`, `valid_skill_id`.
  - Tool: `HostTool`, `ToolContext`, `ToolDescriptor`, `ToolEffect`, `ToolError`, `ToolOutcome`, `ToolScope`, `CancelReason`, `CancelSignal`, `CODE_TOOL_RETRY_LATER`, `ToolArtifacts`, `ArtifactReader` (trait tool-side), `ToolCheckpoint`, `ToolOperationHandle`, `OperationUpdate`, `ToolOperation`, `ToolOperationStatus`, `ToolOperationSummary`.
  - Artifact: `ArtifactInput`, `ArtifactDownload`, `ArtifactRef`, `ArtifactRole`, `FamilyArtifact`, `MAX_SUBMIT_ARTIFACTS`.
  - Session/đọc: `AcceptedTurn`, `AgentResult`, `CallerContext`, `MessageRole`, `MessageView`, `MessageToolCall`, `Page`, `PageRequest`, `ResultError`, `RunBudget`, `RunStatus`, `RunSummary`, `SessionFilter`, `SessionPolicy`, `SessionSearch`, `SessionSummary`, `SubmitOptions`, `TurnSummary`, `HistoryHit`, `HistorySearch`, `CODE_BUDGET_EXHAUSTED`, `CODE_STEP_LIMIT_REACHED`.
  - Quan sát: `FamilySnapshot`, `SessionSnapshot`, `RunSnapshot`, `InvocationSnapshot`, `InvocationStatus`, `ExecutionEvent`, `FeedItem`, `Subscription`.
  - Vận hành: `OperatorContext`, `VerifiedToolResolution`, `WaitingDescendant`.
  - Runtime: `Orchestrator`, `OrchestratorBuilder`, handle `Sessions`, `Operations`, `Artifacts`, `Skills`, `Agents`.
  - Không còn: `LlmBackend`, `LlmProviderConfig`, `ProviderAuth`, `CustomModelExecutor`, `SecretString`, `with_provider_runtime`, `register_tool`.

### Rà soát sau code-review: lý do giữ các export ngoài TK §3.3

- `OperatorContext`, `VerifiedToolResolution`, `WaitingDescendant`: hai kiểu đầu là tham số của `Orchestrator::resolve_interrupted_invocation(operator, session_id, invocation_id, decision)` (không phải `operations()`, `src/run/resolve.rs`); `WaitingDescendant` là kết quả đọc trạng thái chờ của con cháu; host (server) phải dựng/đọc chúng nên không thể để `pub(crate)`.
- `CancelReason` (trả về từ `CancelSignal::reason()`), `CancelSignal`, `OperationUpdate`, `ToolOperation*`, `ToolArtifacts`, `ToolCheckpoint`, `ArtifactReader`: xuất hiện trong chữ ký `HostTool`/`ToolContext`, nên host viết tool phải gọi tên được chúng.
- `CODE_BUDGET_EXHAUSTED`, `CODE_STEP_LIMIT_REACHED`, `CODE_TOOL_RETRY_LATER`: mã lỗi ổn định mà host so sánh khi hiển thị kết quả.
- `pub use model::*` (glob) đã đổi thành danh sách tường minh trong `lib.rs` (`GatewayError`, `ModelGateway`, `ModelMessage`, `ModelParams`, `ModelProvider`, `ModelRequest`, `ModelResponse`, `ModelRole`, `ModelTool`, `ModelToolCall`, `ModelUsage`, `ReasoningEffort`, `StreamEvent`, `StreamSink`, `strip_thinking_blocks`); tập export không đổi.
- Không xóa API nào; việc thu hẹp bề mặt (nếu cần) để quyết định riêng khi server chuyển sang crate.
