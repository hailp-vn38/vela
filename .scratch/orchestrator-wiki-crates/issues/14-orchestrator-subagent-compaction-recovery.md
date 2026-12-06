# 14: `orchestrator`: subagent, compaction, cancel, recovery, shutdown

Status: resolved

**What to build:** Phần còn lại của module `run`: subagent cha–con, chạy liên tục có compaction, cancel lan từ cha xuống con, phục hồi sau crash, shutdown drain. Đây là các hành vi TK §8 coi là rủi ro mất nhiều nhất, nên test cũ phải chuyển đủ.

Xem spec: [Quy tắc chung](../spec.md#quy-tắc-chung-cho-mọi-ticket) (chuyển test trước). TK §4.1 (`run`), §8 (rủi ro khối lượng lớn).

**Blocked by:** 13

## Nguồn (`libs/orchestrator_agent_rs/src/`)

| Phần | File |
|---|---|
| Subagent | `subagent/{manager,outcome,input,mod}.rs` |
| Compaction | `compaction.rs`, `runtime/compact.rs` |
| Recovery | `store/recovery.rs` (984 dòng, phải tách), `orchestrator/recovery.rs` |
| Cancel, shutdown | `orchestrator/lifecycle.rs`, `runtime/terminal.rs` |
| Chờ con, resume | `resume_waiting`, `waiting_descendant` trong `orchestrator/session.rs` |

## Chi tiết

- Tool `subagent` foreground, child session riêng, admission atomic (cha chờ con trong cùng transaction claim).
- Compaction tự động khi vượt `compaction_threshold_percent` của `context_limit_tokens`, giữ `compaction_keep_recent` message gần nhất.
- Cancel cha → con đang chạy. Cancel trong lúc tool chạy: tool nhận `CancelSignal`, sau `shutdown_grace` thì bỏ.
- Recovery khi khởi động: có giới hạn (`max_resume_attempts`), run dở được resume hoặc đánh dấu lỗi `RECOVERY_ATTEMPTS_EXHAUSTED` (giữ mã lỗi này; auto-flow của server đọc nó, xem spec D9). Invocation bị ngắt được `resolve_interrupted_invocation`.
- `shutdown()`: drain, quiesce, join. Run đang chạy được lưu trạng thái để recovery lần sau.
- Mọi mã lỗi public (`ErrorCode`, `CODE_BUDGET_EXHAUSTED`, `CODE_STEP_LIMIT_REACHED`, …) giữ nguyên chuỗi, vì Admin và auto-flow của server so sánh chuỗi.

## Test

- Chuyển: `tests/m3_parent_child.rs` (31), `tests/m4_continuous.rs` (27), `tests/m5_recovery.rs` (51), `tests/m5_process.rs` (4), `src/subagent/tests.rs`.
- `m5_process.rs` có thể spawn chính binary test để giả crash. Được phép vì nằm ở `tests/`, không phải `src/`. Nếu cần tokio feature `process` cho test thì bật trong `[dev-dependencies]`, **không** trong dependency thường.
- Các file `m*_live_provider.rs`, `m8_live_*`, `m9_live_gateway.rs`, `playlist_live.rs` gọi provider thật qua crate `llm`: không chuyển. Ghi danh sách vào Comments.

## Acceptance

- [x] Mọi test của m3, m4, m5_recovery, m5_process có mặt (cùng tên hàm) và xanh, trừ test có lý do bỏ trong Comments.
- [x] `cancel_parent_cancels_active_child`.
- [x] `crash_mid_tool_recovers_on_next_build`: fault hook dừng giữa tool, build lại trên cùng `store_dir` → run tiếp tục hoặc kết thúc đúng như test cũ.
- [x] `cargo tree -p orchestrator -e normal,features` không có tokio `process` (chỉ có ở dev-dependency nếu cần).
- [x] `scripts/agent-test.sh package orchestrator` xanh.

## Comments

### Kết quả (nhánh `worktree-agent-a11bbc60c3bfc0fbc`)

- Nền: nhánh tích hợp `feat/orchestrator-wiki-crates-orchestrator` (11–13). Không kéo WIP `feat/orchestrator-dispatch` / `tool-capabilities` vì phần đó là artifact/tool capability của ticket 15 (đã có sẵn trong nhánh).
- Engine thêm: `run/subagent/` (tool `subagent` foreground, admission atomic qua `admit_child_turn`, chờ con theo event + poll dự phòng), `run/compaction/` (plan thuần + `turn/compact.rs`, compaction chủ động theo ngưỡng và retry một lần khi `ContextOverflow`, `turn/model_step.rs`), `run/recovery.rs` (policy dùng chung: startup, due-retry, sau resolve, `resume_waiting`), `run/resolve.rs` (`resolve_interrupted_invocation`), cancel theo từng run (`Sessions::cancel`, token riêng mỗi worker, cha trước con), `Sessions::{resume_waiting, waiting_descendant}`, worker xử lý invocation còn `requested` của attempt trước (không replay `running`), backoff khi không ghi được tool call (`STORE_UNAVAILABLE` sau 5 lần), slot root nhường khi đang chờ con `waiting_*`, `turn_steps` cho step cap xuyên attempt, build từ chối tool có `timeout() == 0` (`INVALID_TIMEOUT`).
- Tái cấu trúc không đổi hành vi: `turn::Env` thay danh sách tham số dài của worker; `run/mod.rs` tách `builder.rs`, `sessions.rs`; `turn/tool_calls.rs` gom các nhánh tool built-in vào `turn/builtin.rs`.
- Mã lỗi giữ nguyên chuỗi (`RECOVERY_ATTEMPTS_EXHAUSTED`, `TOOL_OUTCOME_UNKNOWN`, `STEP_LIMIT_REACHED`, `BUDGET_EXHAUSTED`, `SHUTTING_DOWN`, …).
- Test đã chuyển (cùng tên hàm): `m3_parent_child` 26/31, `m4_continuous` 25/27, `m5_recovery` 46/51, `m5_process` 4/4 (kể cả `child_entry`; dùng `std::process`, không cần tokio `process`), `src/subagent/tests.rs` → `run/subagent/tests.rs` (3), `compaction.rs` tests → `run/compaction/tests.rs` (6). Test bị hoãn từ 12/13 đã xong: `fast_retry_cancelled`, `running_runs_left_by_a_dead_process_are_resumed_not_stuck`, nửa sau `at50` và `shutdown_waits_for_cooperative_tool_and_commits_its_result`.
- Test mới theo acceptance: `cancel_parent_cancels_active_child` (m3), `crash_mid_tool_recovers_on_next_build` và `crash_mid_mutating_tool_blocks_instead_of_replaying` (m5_recovery; hook `Orchestrator::crash()` của feature `test-support` abort mọi worker không ghi gì rồi nhả store).
- Test bỏ, lý do:
  - `delete_session_removes_whole_family_and_only_that_family`, `delete_session_is_busy_while_a_run_is_active`: cần `sessions().delete` (ticket 15).
  - `budget_inherited_with_reserve`, `child_wait_not_counted`, `budget_hard_stop`, `budget_wrap_up_guidance`, `budget_capped_text_only`, `budget_expired_while_waiting`, `budget_kept_across_attempts`, `two_hour_random_fault_job`, `random_fault_job_stops_at_budget_limit`: cần `submit` kèm `RunBudget` (`SubmitOptions`, ticket 15). Store đã kế thừa budget từ cha sang con; worker chưa áp wrap-up/hard-stop.
  - `migration_preserves_runs`: chỉ còn một migration, không có schema cũ (TK §2 quyết định 2).
  - File live provider không chuyển (gọi provider thật qua `llm`): `m1_live_provider.rs`, `m2_live_provider.rs`, `m3_live_provider.rs`, `m4_live_provider.rs`, `m5_live_provider.rs`, `m6_live_provider.rs`? (không có), `m7_live_provider.rs`, `m8_live_hard_flow.rs`, `m8_live_max_tokens.rs`, `m9_live_gateway.rs`, `playlist_live.rs`.
- Chỗ lệch so với test cũ:
  - Builder chỉ nhận một gateway nên child dùng cùng provider `fake` với model `model-y` (cũ: provider `fake2`); `at13_...` kiểm model và fingerprint `scripted`.
  - Test fingerprint dùng `ScriptedGateway::set_fingerprint` (fingerprint do gateway báo, không còn suy từ endpoint/key); `Setup` trong test mang fingerprint.
  - `fast_retries` đặt trên từng `AgentDefinition.limits` (cũ: theo provider), qua `Setup::set_fast_retries`.
  - `usage_is_recorded_when_reported_and_missing_usage_is_not_an_error`: thiếu usage được ước lượng (hành vi từ ticket 13, `ModelUsage::or_estimated`) thay vì ghi 0.
  - `interrupted_operation_is_protected_until_reconciled`: kiểm bằng SQL `tool_operations`; phần `root_has_active_work` của `list_tool_operations` thuộc ticket 15.
  - `unsettled_run_backs_off_...`: 5 lần không ghi được tool call thì run `interrupted`/`STORE_UNAVAILABLE` (cũ do supervisor, nay do worker).
- Lệch ticket: `Orchestrator::shutdown` đổi lại thành `&self` (idempotent, ticket 13 đã ghi lệch) vì host giữ `Arc<Orchestrator>`, test submit-trong-lúc-shutdown cần; `OwnerLock::release()` nhả lock sớm khi store đóng. `Sessions::cancel/resume_waiting/waiting_descendant` và export `OperatorContext`, `VerifiedToolResolution`, `WaitingDescendant` đưa vào ticket này vì test 14 cần; ticket 15 rà bề mặt cuối.
- `ScriptedGateway` thêm: `push_summary`, `agent_requests`, `summary_requests`, `set_fingerprint`, `push_response_streamed`, `push_result_with`.
- Dependency: không thêm. `cargo tree -p orchestrator -e normal,features` không có tokio `process`; test `m5_process` dùng `tokio::runtime::Builder::new_current_thread` (không cần `rt-multi-thread`).
- Cảnh báo `dead_code` ở `run/executor` đã hết (`safe_name` nay dùng cho thông báo từ chối tool built-in). Còn cảnh báo dead_code ở `store/` và `artifact/` (ticket 15).
- Độ ổn định: shutdown/terminal bọc `settle_sql` để đồng hồ tokio bị pause không vượt qua luồng SQLite; `package orchestrator` xanh ba lần liên tiếp.
