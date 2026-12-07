# 13: `orchestrator`: module `run` cho một agent (supervisor, tool loop, prompt builder)

Status: resolved

**What to build:** Chạy được một turn của một agent: admission bền vững (`submit`), supervisor, executor tool loop tuần tự, prompt builder có base instructions, gọi model qua `ModelGateway`. Chưa có subagent, compaction, recovery (ticket 14).

Xem spec: [D8](../spec.md#d8-gateway-mới-là-modelgateway-duy-nhất). TK §3.3 (dòng tác vụ nền, timeout), §3.4 (base instructions, khung ghép), §4.1 (`run`).

**Blocked by:** 12

## Nguồn (`libs/orchestrator_agent_rs/src/`)

| Phần | File |
|---|---|
| Supervisor | `supervisor.rs`, `store/admission.rs` (đã chuyển ở 12) |
| Executor | `executor/{dispatch,prepare,permissions,schema,outcome,mod}.rs` |
| Runtime turn | `runtime/{mod,model,settle,terminal}.rs` |
| Prompt builder | `prompt.rs`, `base_instructions.md` |
| Builder tối thiểu | `orchestrator/{builder,lifecycle,session,mod}.rs` (phần cần cho test ở ticket này) |
| Test seam | `test_support.rs` (`ScriptedGateway`, fault hook) |

## Chi tiết

- Gateway gọi qua `Arc<dyn ModelGateway>` do builder nhận (`.gateway(..)`). Bỏ `ClientGateway`, `MixedGateway` với `llm`. Giữ cơ chế gộp gateway nội bộ (cần cho recipe ở ticket 18): một `pub(crate)` router chọn gateway theo `provider_id`.
- Prompt builder: base instructions có version (`base_instructions_version()`), rồi `AgentDefinition.instructions`, rồi `<available_skills>`. Bỏ khối `<project_instructions>`. Không đọc file prompt nào trừ `base_instructions.md` nhúng bằng `include_str!`.
- Executor: tool loop tuần tự, timeout tool (`RuntimeConfig.tool_timeout`), cắt output (`tool_output_cap_bytes`, `tool_result_hard_cap_bytes`), quyền tool theo agent.
- Supervisor và vòng nền do crate spawn trên runtime tokio của host. `build()` khởi động, `shutdown()` dừng và join (TK §3.3). Mọi `tokio::spawn` giữ `JoinHandle` để `shutdown()` join được.
- `test-support`: `ScriptedGateway` cài `ModelGateway` (thay `LlmGateway`), fault hook `DropAdmissionTriggers`. Đổi tên kiểu nếu cần, giữ hành vi.
- API tạm thời đủ cho test: `Orchestrator::builder(config).gateway(..).agents(..).host_tools(..).build()`, `sessions().create(..)`, `submit`, `result`, `history`, `shutdown()`. Tên handle theo TK §3.3; ticket 15 hoàn thiện bề mặt.
- `run` là một thư mục module: `run/{mod.rs, supervisor/, executor/, turn/, prompt/}`. File dưới ~300 dòng.

## Test

- Chuyển `tests/m1_single_agent.rs` (18 test), phần tool loop của `tests/m2_tools_skills.rs` (23 test, phần skill scan đã ở 11), `src/executor/tests.rs`.
- Test dùng `tokio::time::pause` cho timeout (TK §3.3, dòng "Timeout, chờ, interval").
- Bỏ test cho `project_instructions`, `with_prompt_path`, `LlmBackend`: ghi lý do vào Comments.

## Acceptance

- [x] Toàn bộ test m1 và phần tool loop của m2 có mặt (cùng tên hàm) và xanh, trừ những test đã ghi lý do bỏ.
- [x] `prompt_has_base_then_instructions_then_skills`: thứ tự ba khối trong system prompt đúng.
- [x] `tool_timeout_uses_paused_clock`: tool treo, `tokio::time::advance` qua `tool_timeout` → invocation `TimedOut` mà test không chờ thật.
- [x] `shutdown_joins_background_tasks`: sau `shutdown().await`, không task nền nào còn chạy (kiểm bằng counter trong `test-support` hoặc `JoinHandle::is_finished`).
- [x] `scripts/agent-test.sh package orchestrator` xanh.

## Comments

### Kết quả (nhánh `worktree-agent-a77247572c27c8dda`)

- Nền: merge `feat/orchestrator-ticket13-tests6` vào nhánh tích hợp (ticket 11, 12). `Cargo.lock` lấy bản nhánh tích hợp (xung đột chỉ ở file này), rồi cargo cập nhật lại.
- Thêm: `run/router.rs` (`GatewayRouter` `pub(crate)`, chọn gateway theo `provider_id`; builder luôn bọc gateway nhận được; test ở `run/router_tests.rs`), `test_support::ScriptedGateway` (cài `ModelGateway`, không có phần summary của compaction), `run/turn/model_call.rs` (fast retry 5s/30s theo `RequestLimits.fast_retries`, ghi `llm_attempts`, split guidance sau hai lần `RequestLimitExceeded`).
- Sửa lỗi trong WIP: `Sessions::history` dùng 50 cố định thay vì `RuntimeConfig.page_size`; worker không dừng khi đã cancel trước bước model kế (shutdown vẫn gọi model thêm một lần); lỗi commit kết quả tool để run kẹt `running` thay vì `Interrupted/TOOL_OUTCOME_UNKNOWN`; `Sessions::{create,submit,history,result}` bọc `settle_sql` để chạy được dưới `tokio::time::pause`.
- Test mới (cùng tên hàm với bản cũ): `tests/m1_single_agent/` (13 test: at42, at46, at50 bản rút gọn, repeated_reconcile, crash_window, build_creates_store, history_cursor, unauthorized, provider_failure, llm_attempt_recorded, fast_retry_then_success, split_guidance, và `concurrent_submit_yields_exactly_one_claim_across_sixteen_callers`, tên khác vì `concurrent_submit_yields_exactly_one_claim` đã có ở `m1_port.rs`) và `tests/m2_tool_loop/` (8 test: at28, at33, at35, hallucinated_subagent, tool_timeout_and_panic, shutdown_waits_for_cooperative_tool, tool_executor_definitions, requires_tools_metadata). Phần còn lại của m1/m2 đã có ở `m1_port.rs` và `runtime_contract/`.
- Test chưa chuyển, lý do:
  - `at18_archived_session_rejects_submit_but_history_stays_readable`, `fast_retry_cancelled`, `live_reconfigure_updates_provider_model_steps_and_prompt`, `active_run_keeps_pinned_skill_snapshot_across_reload`, `reload_skills_discovers_new_edited_and_deleted_skills_and_skips_malformed`, `startup_tolerates_unknown_and_duplicate_skill_configuration`: cần `sessions().archive/cancel`, `agents().reconfigure`, `skills().reload`, getter agent. Thuộc ticket 15 (cancel còn dính 14).
  - `running_runs_left_by_a_dead_process_are_resumed_not_stuck`: recovery khi khởi động, ticket 14. Nửa sau của `at50` (resume turn bị ngắt) và của `shutdown_waits_for_cooperative_tool...` (attempt 1 sau restart) cũng chuyển sang 14; bản ở đây chỉ kiểm lock được nhả và tool result commit đúng một lần.
  - `mandatory_base_and_project_instructions_on_every_request`: bỏ `project_instructions`; phần base đứng đầu được `at46_...` và `prompt_has_base_then_instructions` bao.
  - `build_and_public_scan_share_a_tolerant_skill_catalog`: skill scan đã ở ticket 11.
  - Test cho `with_prompt_path`, `LlmBackend`: không còn API; prompt agent là `with_instructions`.
- Lệch ticket: `run` giữ cấu trúc phẳng hơn gợi ý (`run/{mod,supervisor,router}.rs`, `executor/`, `turn/`, `prompt/`), chưa tách `supervisor/` thành thư mục. `Orchestrator::shutdown(self)` tiêu thụ handle nên không còn gọi lặp được như bản cũ (`&self`); bàn lại ở ticket 15 nếu host cần.
- Dependency: dev-dependency `tokio` bật `test-util`; `futures-util`, `sha2` đến từ WIP artifact (ticket 15).
- WIP artifact (`artifact/`, tool `artifact_read`, `tool_checkpoint`) thuộc 14/15 vẫn nằm trong nhánh (đã biên dịch và có test); ticket 15 hoàn thiện bề mặt.
- Còn cảnh báo `dead_code` ở `run/executor` (hàm cho subagent/recovery chưa dùng): để ticket 14 dùng.

### Rà soát sau code-review

- Tick Acceptance sau khi kiểm: `prompt_has_base_then_instructions_then_skills` (`tests/runtime_contract/skills.rs`), `tool_timeout_uses_paused_clock` (`tests/runtime_contract/tools.rs`), `shutdown_joins_background_tasks` (`tests/runtime_contract/observation.rs`) có mặt và xanh; các test m1/m2 từng hoãn sang ticket 14/15 đã có ở `tests/m1_single_agent/{live_config,retry,lifecycle}.rs` và `tests/m2_tool_loop/skills_reload.rs`; hai test còn lại (`mandatory_base_and_project_instructions...`, `build_and_public_scan_share...`) đã ghi lý do bỏ ở trên.
