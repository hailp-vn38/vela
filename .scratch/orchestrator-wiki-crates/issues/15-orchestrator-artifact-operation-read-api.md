# 15: `orchestrator`: artifact, operation, đọc session và bề mặt public phần agent

Status: ready-for-agent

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

- [ ] Test m6, m7, read_api, m0, provider_runtime có mặt và xanh (trừ test có lý do bỏ trong Comments).
- [ ] `public_api.rs` biên dịch và xanh.
- [ ] `scripts/agent-test.sh package orchestrator` xanh.

## Comments
