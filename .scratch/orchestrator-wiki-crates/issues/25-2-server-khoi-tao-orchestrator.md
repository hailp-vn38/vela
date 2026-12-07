# 25-2: Server: khởi tạo Orchestrator mới, recipe, agent, prompt

Status: ready-for-agent

Tách từ ticket 25 (nhánh `feat/orchestrator-crate-switch`, không merge `main` trước ticket 26).

**Blocked by:** 25-1

## Phạm vi
- `task_flow/mod.rs`, `app/{state,startup,mod}.rs`: `Orchestrator::builder(..).gateway(ServerModelGateway).agents(..).host_tools(..).recipes(..).build()`; một `state.orchestrator`; bỏ `task_manager`, `flow_wiki_engine`, `WikiAutoFlowBinding`, `NormalizedWikiHostTool`.
- Recipe: port `recipes.rs` sang `orchestrator::TaskRecipe`; `recipe_agents.rs` chỉ còn selector agent (root `recipe_<id>` do crate tạo); **quyết định** cách thay tool `recipe_start` (crate chưa có; `task_create` chưa nhận recipe).
- `agent_settings/*`: `AgentDefinition::with_instructions`, `reconfigure` sau `gateway.reload` (D10); xóa `gateway_executor.rs`, `to_orchestrator_provider*`.
- Đăng ký tool wiki/thu thập (25a); prompt theo D14 + hash `OLD_DEFAULT_PROMPTS` cùng commit; bỏ quét `wiki/` (D13); `prompt_tool_contract` dùng `definitions(..)`.
- Config: bỏ `tasks_store_dir`, `store_dir` mặc định `data/orchestrator-store`, sửa `config.example.toml`.

## Acceptance
- [ ] Server khởi động với `ScriptedGateway`; `prompt_tool_contract` và test hash prompt xanh.

## Comments

- `task_flow/mod.rs`: `init_from_app_config_with_catalog_and_observers(config, catalog, memory, LlmObservers, Option<Wiki>)` dựng `Orchestrator::builder(..).gateway(ServerModelGateway).agents(..).host_tools(..).recipes(..)`; `TaskFlowRuntime { orchestrator, model_gateway, autoflow_notify }`. `state.task_manager`, `flow_wiki_engine`, `NormalizedWikiHostTool`, `WikiAutoFlowBinding`, `gateway_executor.rs`, `to_orchestrator_provider*` đã xóa; thêm `state.model_gateway`. `validation.rs` gọi `gateway.reload(catalog)` rồi `agents().reconfigure(defs)` (có kèm selector agent).
- Prompt: `persistence::composed_agent_prompts` trả prompt đã ghép (`<active_subagents>`, `<required_job_skills>`, routing) làm `instructions`; `prompts_dir` vẫn được ghi để xem.
- Recipe: giữ tool `recipe_start` của server, nay gọi `orchestrator.tasks().create(CreateTask{recipe})` qua `OnceLock<Arc<Orchestrator>>`. `recipe_agents.rs` chỉ còn selector (root `recipe_playlist_sources` do crate tạo).
- D14: không prompt nào nhắc tham số đã bỏ nên không có prompt đổi, không thêm hash `OLD_DEFAULT_PROMPTS`. Chỉ `builtin-skills/wiki-page-format` dùng `wiki_tree(include_metadata=true)` → đổi sang `wiki_tree` + `wiki_metadata`.
- Config: bỏ `tasks_store_dir` (struct, `config.example.toml`, test); `deny_unknown_fields` nên config cũ có khóa này sẽ báo lỗi.
- Xóa `submit_wiki_source_analysis` (dựa vào TaskManager/engine cũ) và test đối chiếu executor cũ trong `providers/llm/gateway/tests.rs`: 25-3 / 26 xử lý nơi gọi.
- `wiki_agents.rs`: `WIKI_WRITER_AGENTS` và `is_wiki_task` (D6) cho 25-3.
- Chưa xác minh acceptance (khởi động với `ScriptedGateway`, `prompt_tool_contract`, test hash): `cargo check` còn lỗi ở file thuộc 25-3 (projections, admin/background, knowledge, voice, bridge, wiki_sync, sources_watch, muse closer, admission).
