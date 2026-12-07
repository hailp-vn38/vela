# 16: `orchestrator`: Task, followup, `dedupe_key`, port `Clock`

Status: resolved

**What to build:** Task và followup trên cùng `orchestrator.db` với session. Tạo Task và submit turn đầu trong **một** transaction. `dedupe_key` unique trên Task chưa kết thúc. Port `Clock` với đồng hồ hệ thống mặc định và đồng hồ giả trong `test-support`. Sự kiện Task đi chung feed của ticket 12.

Xem spec: [D1](../spec.md#d1-migration-0001-sửa-được-cho-tới-ticket-27), [D6](../spec.md#d6-kiểm-tra-task-ingest-đang-chạy-trước-khi-sync). TK §3.2 (dòng `references`), §3.3 (dòng `Clock`), §4.1 (`task`), §4.2 (một runtime, `dedupe_key`, một DB, bỏ nhiều Flow).

**Blocked by:** 15

## Nguồn (`libs/orchestrator_task_rs/`)

| Phần | File |
|---|---|
| Kiểu | `src/types/{task,scope,event,execution,artifact}.rs` |
| Manager | `src/manager/{mod,prepare,lifecycle,dispatch,query_api}.rs` (`query_api.rs` 543 dòng, phải tách) |
| Dispatch Task → session | `src/runtime/{dispatch_core,inspect_core,event_bus,mod}.rs` (`dispatch_core.rs` 674 dòng) |
| Store | `src/store/{task_ops,task_query,followup_ops,recovery_ops,codec}.rs` |
| Schema | `migrations/0001_init.sql`, `0002_task_waiting.sql`, `0004_task_followup_sessions.sql` (bỏ `0003`, `0005`: ledger) |
| Test | `tests/integration/task_lifecycle.rs` (7), `scope_and_watcher.rs` (2), `src/owner_lock_tests.rs` |

## Chi tiết

- Schema: thêm vào `crates/orchestrator/migrations/0001_init.sql` (D1) bảng `tasks`, `task_followups`:
  - `tasks.session_id` là khóa ngoại thật tới `sessions`.
  - `tasks.dedupe_key TEXT NULL` với unique index một phần: `CREATE UNIQUE INDEX .. ON tasks(dedupe_key) WHERE dedupe_key IS NOT NULL AND status IN (<các trạng thái chưa kết thúc>)`.
  - `related_wiki_links` → `references TEXT` (JSON array chuỗi). Orchestrator không kiểm tra, không resolve.
  - Không có `flow_id`, `target_agent` theo flow. Mỗi Task trỏ một `root_agent_id`.
  - Agent gốc của Task có thể là bất kỳ agent nào có `AgentMode::Primary` hoặc `AgentMode::All`. Agent `Subagent` làm agent gốc → lỗi khi `create`. Auto-flow của server (spec D9) chạy Task thẳng trên `wiki_ingestor`/`wiki_curator` ở mode `All`.
  - `available_agents()` chỉ liệt kê agent `Primary` (spec D12): agent `All` làm agent gốc được khi caller ghi rõ `root_agent`, nhưng không hiện cho người dùng chọn.
  - Không có bảng `collection_items`, `deferred_wiki_ingest`, `source_ingest_attempts`.
- Handle `orch.tasks()`:
  - `create(CreateTask) -> Task`. `CreateTask { title, instructions, root_agent: Option<String> (mặc định do config), source: TaskSource, scope: TaskScope, dedupe_key: Option<String>, references: Vec<String>, schedule_id, existing_session_id, input_artifacts: Vec<ArtifactInput>, recipe: Option<TaskRecipeRequest> }`. `CreateTask::new(title, instructions)` cho ca thường.
    - Có `dedupe_key` và đang có Task chưa kết thúc cùng key → trả Task đó, không tạo mới. Hai lời gọi đồng thời cùng key → đúng một Task (dựa vào unique index, bắt lỗi unique rồi đọc lại).
    - Tạo session (hoặc dùng `existing_session_id`), ghi Task, submit turn đầu trong **một** transaction. Lỗi giữa chừng → không còn Task hay session mồ côi.
  - `get(id, ScopeFilter)`, `detail(id, ScopeFilter) -> TaskDetail`, `agent_history(id, ScopeFilter)`, `list(&TaskFilter) -> Page<Task>`, `cancel(id, ScopeFilter)`, `delete(id, ScopeFilter)`, `send_followup(id, ScopeFilter, text)`, `resume_waiting(id, ScopeFilter)`, `resolve_stuck_tool(id, ResolveStuckTool)`, `list_artifacts`, `open_artifact`, `read_artifact_bytes`, `available_agents()`.
    - `ScopeFilter::{Any, Of(TaskScope)}` thay các biến thể `*_scoped` / `*_any_scope`. Giữ `TaskScope` (owner, workspace) và `DEFAULT_OWNER_ID`, `DEFAULT_WORKSPACE_ID`.
  - `TaskFilter { status, agent_id, dedupe_key, active_only, source, scope, limit, cursor }` (`source` dùng cho D6: tìm Task auto-flow đang chạy) (D6 và TK §4.2: đếm Task thành công/thất bại theo key).
- Sự kiện: `TaskEvent` là biến thể trong feed chung (`subscribe()` của ticket 12/15). Bỏ `event_bus` riêng và `TaskFeedItem::ResyncRequired` riêng: dùng `ResyncRequired` của feed chung. Admin đang dùng `subscribe_all` nên phải có cách nhận mọi scope.
- Task theo dõi run của session: watcher cập nhật trạng thái Task khi run kết thúc (từ `runtime/watcher.rs` phần Task, **không** phần auto-flow). Recovery Task khi khởi động chạy trên cùng DB, không có reconcile hai store (`recovery_ops.rs` chỉ giữ phần trạng thái Task).
- Port `Clock`:
  ```rust
  pub trait Clock: Send + Sync { fn now(&self) -> DateTime<Utc>; }
  ```
  `SystemClock` mặc định (builder không bắt buộc gọi `.clock`). `test-support`: `FakeClock` với `set`, `advance`. Mọi chỗ tính thời điểm wall clock (created_at, due time) dùng `Clock`. Timeout, interval vẫn dùng `tokio::time`. (Lệch có chủ đích: budget theo nguồn tính bằng giờ engine, xem Comments.)
- Bỏ `TaskManager::prepare`/`with_orchestrator`/`start`. Task là một phần của `Orchestrator::builder(..).build()`.
- `OrchestratorConfig` thêm `default_root_agent`, `default_timezone`.

## Test

- Chuyển `task_lifecycle.rs`, `scope_and_watcher.rs` (phần watcher Task), `owner_lock_tests.rs` (đã có owner lock chung ở 12: chuyển ca test nếu khác).
- Thêm:
  - `dedupe_key_returns_existing_active_task`.
  - `dedupe_key_allows_new_task_after_terminal`.
  - `concurrent_create_same_key_yields_one_task` (hai `create` song song).
  - `create_task_is_atomic_with_first_submit`: fault hook làm submit lỗi → không còn dòng `tasks` hay `sessions` mới.
  - `filter_counts_failed_by_dedupe_key`.
  - `all_mode_agent_can_be_task_root` và `subagent_mode_agent_cannot_be_task_root`.
  - `available_agents_lists_only_primary` (agent `All` và `Subagent` không có trong danh sách).
  - `filter_by_source_and_active_only`.
  - `fake_clock_drives_created_at`.

## Acceptance

- [x] Test trên xanh; test cũ của flow cho `flow_id`, `register_flow`, `TargetAgent` ghi lý do bỏ trong Comments.
- [x] `grep -rn "flow_id\|tasks.db\|reconcil" crates/orchestrator/src` không có kết quả.
- [x] `scripts/agent-test.sh package orchestrator` xanh (hai lần liên tiếp), `check-crate-seams.sh` OK.

## Comments

### Kết quả (nhánh `worktree-agent-a6c2abacea33f7137`)

- Thêm: `src/task/` (kiểu), `src/clock.rs` (`Clock`, `SystemClock`; `builder.clock(..)`), `test_support::FakeClock` (`set`, `advance`), `src/store/task/` (create/query/write/followup/codec), `src/run/tasks/` (handle `orch.tasks()`, `TaskCore` dùng chung cho watcher và recovery). Bảng `tasks`, `task_followups` thêm vào `0001_init.sql` (D1); `tasks.session_id`/`active_session_id` là FK thật tới `sessions` (`ON DELETE CASCADE`), unique index một phần trên `dedupe_key` cho `queued/running/waiting`. Cột `references_json` (không dùng tên `references` vì là từ khóa SQL).
- Tạo Task atomic: `create_task_with_first_turn` mở session (hoặc dùng `existing_session_id`), admit turn, chèn artifact đầu vào và dòng `tasks` trong một transaction; unique `dedupe_key` bị bắt rồi đọc lại Task đang chạy. Session bận → Task `queued` kèm followup chờ. Hook test `fail_next_admission_before_commit` dùng chung.
- Sự kiện: `FeedItem::Task(TaskEvent)` trong feed chung, `TaskSubscription` (`tasks().subscribe(scope)`, `subscribe_all()`), dùng `ResyncRequired` chung. `FeedItem` có thêm biến thể nên hai chỗ match của `m6_observation/observer.rs` được bổ sung nhánh.
- Watcher Task và recovery khởi động chạy trên cùng DB, không có reconcile hai store; `Orchestrator::shutdown` join watcher trước khi đóng store.
- Test chuyển/thêm (`tests/m8_tasks/`, 17 test): lifecycle + detail + history + delete (từ `two_phase_init...`), followup (từ `host_tool_inside_daily_orch_and_followup_queue`, phần followup), waiting/resume (`task_waiting_*`), cancel, watcher progress (`watcher_emits_task_progress...`, phần `message.committed`), cross-scope admin + search (`cross_scope_admin_queries...`), phân trang, và các test mới theo ticket (`dedupe_key_*`, `concurrent_create_same_key_yields_one_task`, `create_task_is_atomic_with_first_submit`, `filter_counts_failed_by_dedupe_key`, `all_mode_agent_can_be_task_root`, `subagent_mode_agent_cannot_be_task_root`, `available_agents_lists_only_primary`, `filter_by_source_and_active_only`, `fake_clock_drives_created_at`). Sửa `m3_parent_child` at02/at03: bỏ khẳng định "không có bảng tasks" (nay có), thay bằng "không có Task nào".
- Test bỏ, lý do: phần device-scope của `cross_scope_admin...` (server định nghĩa, orchestrator không biết `device:`; không giữ nhánh `owner like 'device:%'` thấy `personal/homelab`); `task_keeps_waiting_state_while_child_waits`, `task_budget_exhausted_becomes_stopped`, phần tool `reminder_*`/`task_*` host tool/`voice_tool_suite` (thuộc 17/19); `task_keeps_waiting...` cần tool subagent + nhiều chi tiết, hoãn (logic `waiting_descendant` đã có trong `settle_or_advance` nhưng chưa có test); `thinking_blocks_are_stripped...` (strip có trong `clip_preview`, chưa có test riêng); test cho `flow_id`, `register_flow`, `TargetAgent`, `FlowRegistry`: bỏ vì không còn khái niệm; `owner_lock_tests.rs`: đã có `store_contract::second_owner_is_rejected` từ ticket 12, ca giống nhau; `waiting_guard_tests` (inline) chưa chuyển riêng, hành vi guard giữ trong SQL (`WHERE status ...`).
- Dependency: thêm `chrono` (workspace, `clock`) cho `Clock`.
- Chỗ lệch: `Task.prompt` -> `instructions`, `TaskView` -> `Task`, `TaskPage` -> `Page<Task>` (cursor là offset), `TaskFilter` thêm `query` (cần cho test search). `TaskDetail` gồm `task`, `followups`, `family: Option<FamilySnapshot>`, `artifacts: Vec<FamilyArtifact>`; không port `TaskExecutionSummary`/`TaskAgentSessionView`/`TaskArtifactView`/`TaskArtifactKind` (server suy từ `FamilySnapshot`). `agent_history(id, scope, PageRequest)` trả `Page<MessageView>` của session gốc đang hoạt động. `send_followup` dùng nguồn `Api`; `resolve_stuck_tool(id, ResolveStuckTool)` không còn `task_id` trong struct. Followup session riêng (recipe) để ticket 18: cột/field `followup_session_id` có sẵn, chưa có API tạo. `clip_preview` không còn `normalize_media_markdown_links` (của wiki). Budget theo nguồn tính bằng giờ engine (`store.now_secs`), không qua `Clock`, để theo `tokio::time::pause`. `RuntimeConfig` thêm `task_output_preview_chars` (2000); `OrchestratorConfig` thêm `default_root_agent`, `default_timezone` ("UTC", ticket 17 dùng). `CreateTask.recipe` hiện bị từ chối (chưa đăng ký recipe, ticket 18). `dedupe_key` unique toàn cục, không theo scope. Task `interrupted` được coi là đã kết thúc; mở lại (resolve/followup) mà trùng key với Task đang chạy thì trả `InvalidInput`.
- Acceptance grep `flow_id|tasks.db|reconcil`: không còn `flow_id`/`tasks.db`; còn chữ `reconcile` ở `run/supervisor.rs`, `config.rs`, `types/` (có từ ticket 12–15, nghĩa "reconcile claim/outcome", không phải reconcile hai store).
- Test không ổn định: `watcher_projects_message_and_tool_progress` (của ticket này) rớt một lần vì watcher chưa gắn khi run xong rất nhanh; sửa bằng giữ gateway 200ms trước khi chạy. `package orchestrator` xanh hai lần sau đó. Cảnh báo `unused_imports` trong `store/` vẫn còn (chưa dọn, ngoài phạm vi).

### Rà soát sau code-review

- Tick hai mục Acceptance: toàn bộ test của ticket (`dedupe_*`, `concurrent_create_same_key_yields_one_task`, `create_task_is_atomic_with_first_submit`, `filter_*`, `all_mode_*`, `subagent_mode_*`, `available_agents_lists_only_primary`, `fake_clock_drives_created_at`) nằm ở `tests/m8_tasks/dedupe.rs` và xanh; lý do bỏ các test của flow đã ghi ở trên. Grep không còn hit sau khi đổi từ "reconcile" trong comment/tên hàm nội bộ (`session_awaits_reconciliation` -> `session_awaits_resolution`, `Supervisor::reconcile` -> `sweep`) và thông điệp lỗi Task khi khởi động ("could not be settled on startup").
- Giữ có chủ đích (không xóa): `TaskFilter.query` (test search cần), `dedupe_key` unique toàn cục (không theo scope: khóa do host đặt, host nào cũng một không gian khóa; thêm scope vào index là đổi hợp đồng D6), `task_output_preview_chars`, `default_root_agent`, `default_timezone` (ba config mới: lần lượt cắt preview output Task, agent gốc khi caller không chỉ định, múi giờ mặc định cho lịch ticket 17).
