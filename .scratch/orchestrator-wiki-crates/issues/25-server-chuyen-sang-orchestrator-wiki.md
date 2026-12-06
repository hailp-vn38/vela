# 25: Server chuyển sang `orchestrator` + `wiki`, bỏ 3 lib

Status: ready-for-agent

**What to build:** `vela-server` chạy hoàn toàn trên `crates/orchestrator` và `crates/wiki`. `Cargo.toml` không còn `orchestrator-agent`, `orchestrator-flow`, `llm-wiki-rs`. Ledger thu thập và lựa chọn deferred nằm trong `voice-agent.db`. Vòng auto-flow **chưa** có (ticket 26).

Làm trên nhánh tích hợp `feat/orchestrator-crate-switch` (spec: [Thứ tự và nhánh](../spec.md#thứ-tự-và-nhánh)). Không merge vào `main` trước khi ticket 26 xong.

Xem spec: D2, D4, D5, D6, D7, D8, D10. TK §3.1, §3.2, §3.3 ("Interface server thấy"), §3.4, §6, §7 bước 5.

**Blocked by:** 10, 19, 20, 21, 22, 23, 24

## Phạm vi (khảo sát 2026-12-06: 48 file import `orchestrator_agent_rs`, 28 file import `orchestrator_flow_rs`)

| Nhóm | File chính | Việc |
|---|---|---|
| Khởi tạo | `services/task_flow/mod.rs` (`init_orchestrator_and_task_manager`, `init_wiki_engine`, `open_wiki_engine`, `spawn_job_session_reaper`, `release_terminal_job_sessions_with_context`, `submit_wiki_source_analysis`, `wiki_domain_options`), `app/startup.rs`, `app/state.rs`, `app/mod.rs` | Dựng `Orchestrator::builder(..).gateway(ServerModelGateway).agents(..).host_tools(..).recipes(..).build()`; bỏ hai pha `prepare`/`with_orchestrator`/`start`; bỏ `WikiAutoFlowBinding`; `state.task_manager` + `state.orchestrator` thành một `state.orchestrator: Option<Arc<Orchestrator>>`; xóa `state.flow_wiki_engine` (ticket 09), mọi chỗ dùng `state.wiki` |
| Agent, prompt | `agent_settings/{resolution,specs,persistence,validation}.rs`, `workspace_seed.rs`, `recipe_agents.rs` | `AgentDefinition::with_instructions(String)` từ prompt đã ghép (ticket 21 + phần ghép `<active_subagents>`, `<required_job_skills>`, routing); `validation.rs` gọi `orch.agents().reconfigure(defs)` sau `gateway.reload(catalog)` (D10); `prompts_dir` vẫn ghi để xem nhưng orchestrator không đọc |
| Gateway | `agent_settings/{gateway_executor.rs, provider_catalog/resolved.rs}` | Xóa `to_orchestrator_provider*` và `GatewayOrchestratorExecutor` (lõi đã ở `model_gateway/`, ticket 20) |
| Tool | `services/task_flow/tools/*` (22–24), `memory_tools.rs`, `charts/`, `fetch_rendered*`, `muse_task/*`, `recipe_start.rs`, `recipes.rs` | Đổi `orchestrator_agent_rs::{HostTool, ToolContext, ..}` → `orchestrator::*`; xóa `NormalizedWikiHostTool` nếu chỉ còn bọc tool wiki |
| Tool wiki | `services/task_flow/tools/wiki.rs` (mới) | Bọc mỗi tool của `wiki.tools().definitions(&Policy::agent_default())` thành một `orchestrator::HostTool`; `execute` gọi `wiki.tools().call(&CallCtx { access, cancel: ctx.cancel_token(), budget: ReadBudget::for_context_limit(cfg.context_limit_tokens) }, ..)`. `Access::ReadWrite` chỉ cho agent được quyền ghi (giữ quy tắc của `WikiEngineBridgeTool`, `wiki_readonly_host_tools`) |
| Tool thu thập | từ flow: `add_to_sources.rs`, `source_identity.rs`, `youtube.rs` (`yt_list_playlist`, `yt_fetch_transcript`, `collection_status`), `pdf.rs` (`anydoc_save_to_sources`) | Chuyển vào `services/task_flow/tools/{sources/, youtube/, pdf/}`; ghi source qua `wiki.files()`; ledger qua `autoflow/ledger.rs` |
| Ledger | `services/task_flow/autoflow/{mod.rs, ledger.rs}` (mới), `crates/vela-server/migrations/0150_autoflow_ledger.sql` | Bảng `collection_items` (giữ schema của flow `0003`) và `deferred_wiki_ingest` (schema `0005`). **Không** có `source_ingest_attempts` (spec D9). Ledger không lưu `task_id`. API: `defer_for_video`, `record_deferred_source_path`, `resume_for_video`, `resume_for_source_path`, `deferred_video_ids`, `deferred_paths`, và các hàm `collection_items` mà tool thu thập cần |
| Task, schedule | `app/admin/background/{jobs,artifacts,settings}.rs`, `services/task_flow/{projections,recipe_start,voice}.rs`, `services/notification_hub/bridge.rs` | `TaskManager::*` → `orch.tasks()`/`schedules()`; `bridge.rs` nhận biết Task wiki bằng `task.source == TaskSource::Autoflow || task.agent_id == "wiki_root"` thay cho `flow_id == "wiki"` (D6); `*_any_scope` → `ScopeFilter::Any`; `subscribe_all` → `orch.subscribe()` lọc `TaskEvent`; `TaskFeedItem` → `FeedItem` |
| Voice | `services/task_flow/voice.rs` | `voice_tool_suite()` → `orch.task_tools()`; `execute_raw_scoped` → `call_raw(&scope, ..)`; `tool_specs()` → `definitions()` |
| Admin projection | `services/task_flow/projections.rs`, Admin background | Chuẩn hóa link media khi hiển thị message làm ở projection (thay `normalize_media_markdown_links` của flow, TK §3.2) |
| Muse | `providers/llm/gateway/muse/*`, `muse_task/closer.rs` | `list_tool_operations` → `orch.operations().list`; `mark_remote_session_deleted` → `orch.sessions().mark_remote_deleted` (D7) |
| Sync | `app/wiki_sync/mod.rs::ingest_job_running` | `orch.tasks().list(&TaskFilter { source: Some(TaskSource::Autoflow), active_only: true, limit: Some(1), .. })` (D6: Task auto-flow không chạy dưới `wiki_root` nữa) |
| Knowledge Admin | `app/admin/knowledge/processing.rs` | `quarantined_sources`/`release_quarantined_source`: tạm trả danh sách rỗng / `NotFound` với comment "ticket 26"; không xóa route |
| Deferral | `services/task_flow/mod.rs` (`defer_wiki_ingest_for_video`, `record_deferred_wiki_source_path`, `resume_wiki_ingest_*`, `deferred_wiki_ingest_video_ids`), media pipeline | Gọi `autoflow::ledger` thay vì `TaskManager` |
| Config | `config/orchestrator_wiki.rs` | Bỏ `tasks_store_dir` (Task nằm trong `store_dir`). `store_dir` mặc định `data/orchestrator-store`. Validation và `config.example.toml` sửa theo |
| Test hỗ trợ | `services/task_flow/{tests*.rs, tests/}`, `crates/vela-server/tests/**` | Dùng `orchestrator::test_support::{ScriptedGateway, FakeClock}` |
| Log | `services/system/logs/sanitize.rs` | Bỏ target `llm_wiki`, `orchestrator_agent_rs`, `orchestrator_flow_rs`; thêm `orchestrator` |

## Thứ tự commit gợi ý (mỗi commit cố gắng build được; test xanh ở commit cuối)

1. Migration `0150_autoflow_ledger.sql` + `autoflow/ledger.rs` + test ledger (độc lập, xanh ngay).
2. `tools/wiki.rs` + test bọc tool (chạy trên `wiki` + `orchestrator::test_support`, chưa đăng ký).
3. Chuyển tool thu thập sang server (dùng `wiki` + ledger), test ở mức tool.
4. Đổi trait `HostTool` của mọi tool server sang `orchestrator::HostTool`.
5. Khởi tạo mới trong `services/task_flow/mod.rs` + `state.rs` + `startup.rs`; xóa đường cũ.
6. Admin background, voice, notification, muse, wiki_sync, projections.
7. Bỏ 3 lib khỏi `Cargo.toml` (gốc và server), xóa code chết, sửa test, `config.example.toml`.

## Chi tiết khác

- Server không có code xử lý store cũ (TK §7 bước 5): không đọc `tasks.db`, không đọc schema agent store cũ. `store_dir` cũ có DB schema cũ → lỗi migrate rõ ràng là đủ (ticket 27 xóa trước khi chạy).
- `prompt_tool_contract` (ticket 21): đổi danh sách tool task cố định thành `orchestrator::task::tools::definitions(..)`.
- `references` của Task/Schedule: server đổi `related_wiki_links` ở projection/Admin JSON nếu Admin Web đang đọc trường đó. Giữ tên trường JSON phía Admin Web để không phải sửa web (ghi vào Comments nếu buộc phải đổi web).
- Không giữ alias kiểu cũ hay shim tương thích.

## Acceptance

- [ ] `grep -rnE "orchestrator_agent_rs|orchestrator_flow_rs|llm_wiki" crates/` không còn kết quả.
- [ ] `Cargo.toml` gốc và của server không còn `orchestrator-agent`, `orchestrator-flow`, `llm-wiki-rs`; `cargo tree -p vela-server` không có chúng.
- [ ] `crates/vela-server` không còn `tasks_store_dir`, `TaskManager`, `WikiAutoFlowBinding`.
- [ ] Test tích hợp: build server state với `ScriptedGateway`, tạo Task qua Admin API → Task chạy xong, Admin đọc được detail và history; tạo reminder qua `call_raw` → schedule có trong `schedules().list`.
- [ ] `prompt_tool_contract` xanh với danh sách từ crate.
- [ ] `scripts/agent-test.sh full` xanh (test của auto-flow chưa có; test cũ của server về auto-flow, nếu có, đánh dấu chuyển sang ticket 26 trong Comments, không `#[ignore]` im lặng).
- [ ] Chạy server local với config dev trên `data/` **tạm** (thư mục mới, không phải `data/` thật): khởi động không lỗi, tạo Task từ Admin Web chạy được với provider dev. Ghi kết quả vào Comments.

## Comments
