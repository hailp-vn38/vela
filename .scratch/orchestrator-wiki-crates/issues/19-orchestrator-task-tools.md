# 19: `orchestrator`: catalog `task::tools` và bề mặt public phần Task

Status: ready-for-agent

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

- Tool (giữ nguyên tên, schema): `task_create`, `task_list`, `task_detail`, `task_followup`, `task_cancel`, `task_delete`, `reminder_create`, `reminder_list`, `reminder_complete`, `reminder_delete`. Đối chiếu lại với `catalog.rs` và ghi danh sách cuối vào Comments.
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

- [ ] Test trên xanh.
- [ ] `public_api.rs` (phần agent + Task) biên dịch và xanh.
- [ ] `scripts/agent-test.sh package orchestrator` xanh; `scripts/check-crate-seams.sh` xanh.

## Comments
