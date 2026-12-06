# 13: `orchestrator`: module `run` cho một agent (supervisor, tool loop, prompt builder)

Status: ready-for-agent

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

- [ ] Toàn bộ test m1 và phần tool loop của m2 có mặt (cùng tên hàm) và xanh, trừ những test đã ghi lý do bỏ.
- [ ] `prompt_has_base_then_instructions_then_skills`: thứ tự ba khối trong system prompt đúng.
- [ ] `tool_timeout_uses_paused_clock`: tool treo, `tokio::time::advance` qua `tool_timeout` → invocation `TimedOut` mà test không chờ thật.
- [ ] `shutdown_joins_background_tasks`: sau `shutdown().await`, không task nền nào còn chạy (kiểm bằng counter trong `test-support` hoặc `JoinHandle::is_finished`).
- [ ] `scripts/agent-test.sh package orchestrator` xanh.

## Comments
