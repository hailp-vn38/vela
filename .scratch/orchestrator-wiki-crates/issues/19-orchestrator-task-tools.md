# 19: `orchestrator`: catalog `task::tools` và bề mặt public phần Task

Status: resolved

**What to build:** Catalog tool task/reminder: `definitions()` và `call_raw(scope, name, json)`. Agent được cấp quyền tự thấy các tool này mà host không phải chuyển qua lại. Kênh voice của server là một caller khác của `call_raw`. Khóa bề mặt public phần Task.

Xem spec: [Interface đích](../spec.md#interface-đích). TK §3.4 (test thỏa thuận tên tool: tên tool task phải có trong `task::tools`), §4.1 (`task::tools`), §4.2 ("Tool task/reminder tự đăng ký").

**Blocked by:** 17, 18

## Nguồn

| Phần | File |
|---|---|
| Catalog | `libs/orchestrator_task_rs/src/tools/catalog.rs` |
| Kênh voice | `src/tools/voice_handler.rs` (`TaskToolSuite`, `execute_raw_scoped`, `build_tool_specs_for_agents`, `TaskToolSpec`) |
| Bọc `HostTool` | `src/tools/host_adapter.rs` |
| Caller ở server | `crates/vela-server/src/services/task_flow/voice.rs` (dùng `voice_tool_suite()`, `tool_specs()`, `execute_raw_scoped`, `available_agents()`) |

## Chi tiết

- Tool (giữ nguyên tên; schema kết quả đổi theo spec D15): `task_create`, `task_list`, `task_detail`, `task_followup`, `task_cancel`, `task_delete`, `reminder_create`, `reminder_list`, `reminder_complete`, `reminder_delete`. Đối chiếu lại với `catalog.rs` và ghi danh sách cuối vào Comments.
- `orchestrator::task::tools` (module public):
  ```rust
  pub fn definitions(agents: &[AgentCatalogEntry]) -> Vec<TaskToolSpec>;   // schema có enum agent
  impl Orchestrator { pub fn task_tools(&self) -> TaskTools }
  impl TaskTools {
      pub fn definitions(&self) -> Vec<TaskToolSpec>;
      pub async fn call_raw(&self, scope: &TaskScope, name: &str, args: Value) -> Result<Value, TaskToolError>;
  }
  ```
  Crate không biết "voice" hay device. Tên kiểu không chứa "voice".
- Enum agent trong schema `task_create`/`reminder_create` lấy từ `tasks().available_agents()`, tức chỉ agent `Primary` (spec D12). `call_raw` với agent ngoài enum → lỗi như hiện nay.
- Agent: `AgentDefinition` khai tool task trong danh sách tool của nó như tool thường; `build()` tự đăng ký `HostTool` nội bộ cho các tên thuộc catalog, scope lấy từ `CallerContext` của run. Server không còn đưa các tool này vào `host_tools`.
- Tool tạo Task từ trong run dùng cùng `tasks().create` (transaction của ticket 16). `references` thay `related_wiki_links` trong kiểu Rust; **schema JSON của tool giữ tên trường `related_wiki_links`** để prompt không đổi (TK §3.2), ánh xạ sang `references` khi gọi.
- `crates/orchestrator/tests/public_api.rs` bổ sung: `tasks()`, `schedules()`, `task_tools()`, `CreateTask`, `TaskFilter`, `ScopeFilter`, `TaskScope`, `TaskStatus`, `TaskEvent`, `CreateSchedule`, `ScheduleView`, `TaskRecipe`, `RecipeMetadata`, `Clock`, `FakeClock` (dưới `test-support`).
- Rà lại toàn bộ `lib.rs`: export khớp TK §3.3 + spec D5, D6, D7, D10. Ghi danh sách export cuối cùng (phần Task) vào Comments.

## Test

- Chuyển test catalog và voice handler của flow (inline hoặc ở `tests/integration/`), phần `sources_guardrails.rs` nếu kiểm tra tool task (phần kiểm tra source thuộc auto-flow: để ticket 26, ghi vào Comments).
- Thêm:
  - `agent_with_task_tool_gets_it_without_host_registration`.
  - `call_raw_task_create_respects_scope`.
  - `related_wiki_links_maps_to_references`.
  - `definitions_list_matches_catalog_names` (danh sách tên cố định trong test; ticket 21 dùng cùng danh sách cho test thỏa thuận).
  - `task_create_enum_excludes_all_mode_agents`.

## Acceptance

- [x] Test trên xanh.
- [x] `public_api.rs` (phần agent + Task) biên dịch và xanh.
- [x] `scripts/agent-test.sh package orchestrator` xanh; `scripts/check-crate-seams.sh` xanh.

## Comments

### Kết quả (nhánh `worktree-agent-a5de7935da55e4c04`)

- Thêm: `src/task/tools/{mod,catalog}.rs` (catalog thuần: `definitions(&[AgentCatalogEntry])`, `TaskToolSpec`, `TaskToolError` = alias `OrchestratorError`), `src/run/task_tools/{mod,call,reminder,args,host}.rs` (`TaskTools`, `Orchestrator::task_tools()`, `call_raw`, `HostTool` nội bộ). `mod task` trong `lib.rs` thành `pub mod task` để có đường `orchestrator::task::tools::definitions`; export gốc thêm `TaskTools`, `TaskToolSpec`, `TaskToolError`.
- Danh sách tool cuối (khớp `catalog.rs` của flow): `task_create`, `task_followup`, `task_list`, `task_detail`, `task_cancel`, `task_delete`, `reminder_create`, `reminder_list`, `reminder_complete`, `reminder_delete`. Tên tham số giữ nguyên, kể cả `target_agent`, `related_wiki_links` (ánh xạ sang `references`).
- Agent tự thấy tool: `build()` luôn thêm 10 `HostTool` nội bộ vào bản đồ tool (host đăng ký trùng tên -> `DuplicateTool`); agent khai tên trong `allowed_tools`. Scope lấy từ `ToolContext::scope()` (owner/workspace của run). Descriptor tính mỗi lần gọi nên enum `target_agent` luôn theo `available_agents()` hiện tại. HostTool giữ `Weak<Core>` qua một slot do `build()` điền sau cùng (tránh vòng tham chiếu).
- Refactor nhỏ cần cho việc này: `Orchestrator` nay là vỏ `Arc<Core>` (`Deref<Target = Core>`, `Clone`), các trường chuyển vào `Core` (không đổi hành vi, không đổi API public) để tool trong run dựng lại handle `tasks()/schedules()` mà không cần vay `&Orchestrator`.
- Enum agent: chỉ `Primary` (và không phải root recipe). `call_raw` với `target_agent` ngoài enum (kể cả agent `All`) -> `InvalidInput`, cho cả `task_create` và `reminder_create`. Lệch: không còn nhận `canonical_key` (`flow/agent`), chỉ `agent_id`.
- Lệch kết quả JSON so với flow: bỏ `flow_id`; `task_list` trả `{count, tasks, next_cursor}` (không còn `total`); `task_detail` trả `{task, followups, sessions[]}` (session: id, parent, agent_id, run_status, steps, invocations, `recent_messages` khi `include_messages`) thay cho `root_agent/subagents`; `task_list.status` enum thêm `waiting`, `stopped`; `reminder_list` "pending" (mặc định) = `active_only` (pending + active), giá trị khác là trạng thái chính xác, giá trị lạ -> `InvalidInput` (flow trước lọc im lặng). `source` của Task tạo từ tool: sau review, theo spec D15 (`call_raw` dùng nguồn host đặt qua `with_source`, mặc định `Api`; đường agent lấy nguồn của Task chứa session).
- Test (`tests/m10_task_tools.rs`, 6): 5 test theo ticket + `reminder_tools_round_trip` (phần `list_schedules`/`reminder_*` ticket 17 hoãn sang đây). `public_api.rs` thêm `task_names_are_public` + `the_task_surface_works_end_to_end`.
- Test bỏ, lý do: test catalog/voice handler của flow không có trong crate 0.6.1 đã publish nên không chuyển; `sources_guardrails.rs` phần kiểm tra source thuộc auto-flow: để ticket 26. `TaskToolSuite`, `execute_raw_scoped`, `build_tool_specs_for_agents` không port (thay bằng `TaskTools`).
- Export phần Task cuối (`lib.rs`): `Tasks`, `Schedules`, `TaskTools`, `CreateTask`, `TaskFilter`, `ScopeFilter`, `TaskScope`, `Task`, `TaskDetail`, `TaskStatus`, `TaskSource`, `TaskEvent`, `Followup`, `FollowupStatus`, `ResolveStuckTool`, `StuckToolDecision`, `AgentCatalogEntry`, `TaskRecipeRequest`, `CreateSchedule`, `ScheduleFilter`, `ScheduleView`, `ScheduleKind/ActionKind/SessionMode/Status`, `Priority`, `TaskRecipe` + kiểu recipe, `Clock`, `SystemClock`, `TaskSubscription`, `TaskToolSpec`, `TaskToolError`, `DEFAULT_OWNER_ID/WORKSPACE_ID`; `test_support::FakeClock`. Không export: `RecipeProviderRuntime`, `Core`.
- Dependency: không thêm.
- Test không ổn định: `package orchestrator` rớt lần đầu sau build nguội ở `m6_observation` (`child_start < child_done && child_done < parent_done`), chạy lại xanh; không sửa.

### Rà soát sau code-review: lý do giữ

- ~~`TaskSource::Voice` cố định cho tool tạo Task~~: đã bỏ sau review (trái quy tắc crate không biết voice). Thay bằng `TaskTools::with_source` và kế thừa nguồn Task cha (spec D15); test `call_raw_task_create_uses_the_source_set_by_the_host`, `agent_created_task_inherits_the_source_of_its_task`. Ticket 25: kênh giọng nói của server gọi `with_source(TaskSource::Voice)` để giữ budget voice.
- Đổi schema/kết quả JSON so với flow (bỏ `flow_id`, `task_list` trả `{count, tasks, next_cursor}`, `task_detail` trả `{task, followups, sessions[]}`) là hệ quả của mô hình dữ liệu mới (Task nằm trong store chung của orchestrator, không còn `flow_id`); tên trường vào của schema (kể cả `related_wiki_links`) giữ nguyên để prompt không đổi. Server (ticket 25/26) cập nhật nơi đọc kết quả.
- `dedupe_key` toàn cục, `TaskFilter.query`, ba config mới: xem Comments ticket 16.
- `OperatorContext`, `VerifiedToolResolution`, `WaitingDescendant`, `CancelReason` và các export ngoài TK §3.3: xem Comments ticket 15.
