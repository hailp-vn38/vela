# 18: `orchestrator`: recipe

Status: resolved

**What to build:** Task chạy theo recipe (chuỗi bước có kiểm tra tham số) nằm trong orchestrator. Server khai báo recipe qua builder; runtime chạy bước recipe là chi tiết bên trong.

Xem spec: [D5](../spec.md#d5-recipe-nằm-trong-orchestrator-server-khai-báo-recipe). TK §3.3 (kiểu `RecipeMetadata` trong bề mặt), §4.1 (`task`: recipe).

**Blocked by:** 16

## Nguồn

| Phần | File |
|---|---|
| Recipe, `RecipeProviderRuntime` | `libs/orchestrator_task_rs/src/recipe.rs` (655 dòng, phải tách) |
| Đăng ký, kiểm tra registry | `src/manager/mod.rs::recipe_provider_runtime`, `register_recipe`, `validate_recipe_registry` |
| Gộp gateway | `libs/orchestrator_agent_rs/src/gateway/runtime.rs` (`RuntimeGateway`, `MixedGateway`) |
| Test | `tests/integration/task_recipes.rs` (9) |
| Caller ở server | `services/task_flow/{recipes.rs,recipe_agents.rs,recipe_start.rs}`, `mod.rs` (đoạn `register_recipe` → `with_provider_runtime` → `validate_recipe_registry`) |

## Chi tiết

- `pub trait TaskRecipe` giữ hợp đồng cũ (metadata, schema tham số, quyết định bước). Kiểu public: `TaskRecipe`, `RecipeMetadata`, `RecipeDecision`, `RecipeProgress`, `RecipeStepKind`, `RecipeStepOutline`, `RecipeValidationError`, `TaskRecipeView`, `TaskRecipeRequest`, `validate_recipe_params`, `validate_recipe_schema`.
- `Orchestrator::builder(..).recipes(Vec<Arc<dyn TaskRecipe>>)`.
- `RecipeProviderRuntime` thành `pub(crate)`: nó là một gateway nội bộ phục vụ alias provider của recipe, ghép với `ModelGateway` của server qua router nội bộ của ticket 13. Alias recipe trùng alias của `gateway.providers()` → lỗi cấu hình khi build.
- `build()` gọi kiểm tra registry (thay `validate_recipe_registry` mà server tự gọi): recipe tham chiếu tool không có trong `host_tools`/tool nội bộ, hoặc agent không có → lỗi cấu hình.
- `tasks().available_recipes()` cho Admin (`app/admin/background/jobs.rs`).
- Tạo Task có `recipe: Some(..)` qua `tasks().create`; tham số sai → lỗi `RecipeValidationError` mà server đọc được bằng mã (giữ `recipe_validation_error` của server dùng được: mã lỗi và field giữ nguyên chuỗi).

## Test

- Chuyển `tests/integration/task_recipes.rs` (9 test) và test inline của `recipe.rs`.
- Thêm `build_rejects_recipe_with_unknown_tool`, `recipe_alias_conflict_is_config_error`.

## Acceptance

- [x] 9 test recipe cũ có mặt và xanh; riêng `a_pinned_recipe_version_missing...` được thay bằng `a_recipe_missing_after_restart_is_not_resumed...` với khẳng định mới (`RECOVERY_BLOCKED`), đã chốt ở spec D5.
- [x] `RecipeProviderRuntime` không có trong export public (`public_api.rs` không dùng được nó).
- [x] `scripts/agent-test.sh package orchestrator` xanh.

## Comments

### Kết quả (nhánh `worktree-agent-a187b3fb64291054c`)

- Thêm `src/recipe/` (`mod.rs` kiểu + trait, `schema.rs` `validate_recipe_params/schema`, `set.rs` `RecipeSet` + kiểm tra tham chiếu + root agent, `gateway.rs` `RecipeProviderRuntime` `pub(crate)` là một `ModelGateway`, `view.rs` `TaskRecipeView` + `model_transcript`, `tests.rs` 7 test inline cũ/mới), `src/run/tasks/recipe.rs` (progress và followup session). Public: `TaskRecipe`, `RecipeMetadata`, `RecipeDecision`, `RecipeProgress`, `RecipeStepKind`, `RecipeStepOutline`, `RecipeValidationError`, `TaskRecipeView`, `validate_recipe_params`, `validate_recipe_schema`; `TaskRecipeRequest` có từ 16. `RecipeProviderRuntime` và `validate_recipe_registry` không export.
- API: `builder.recipes(Vec<Arc<dyn TaskRecipe>>)`, `builder.recipe_context_limit_tokens(n)` (mặc định 1_000_000, thay hằng của server), `tasks().available_recipes()`, `TaskDetail.recipe: Option<TaskRecipeView>`, `ConfigReason::InvalidRecipe`.
- Root agent của recipe do orchestrator tạo (`recipe_<id>`, provider `recipe`, model `<id>@<version>`, tool = host_tools của outline + `subagent` nếu có bước Agent, `allowed_subagents` = sub_agents, `steps = max_steps`), server không còn khai báo (bỏ `recipe_agents.rs` ở ticket 19). Agent này bị loại khỏi `available_agents()` và khỏi chọn root mặc định. `reconfigure` giữ chúng. Server định nghĩa agent cùng id `recipe_<id>` thì lỗi `DuplicateAgentId`.
- `build()`: recipe id/version/max_steps/schema sai hoặc trùng id, bước Tool/Agent khai báo sai, sub-agent không có -> `InvalidRecipe`; tool không có trong host_tools (tool nội bộ `subagent/skill/artifact_read` được chấp nhận) -> `UnknownTool`; gateway của server đã có provider `recipe` -> `ProviderRuntimeConflict`. Một id chỉ một version.
- Tạo Task: `CreateTask.recipe` validate qua `TaskRecipe::validate_params`; sai thì `InvalidInput` với message `validation_path=<path>: <message>` (giữ nguyên chuỗi cho `recipe_validation_error` của server). Title rỗng lấy từ `title_for_params` hoặc `"<title> v<version>"`; `instructions` = JSON tham số đã chuẩn hóa; `root_agent` khác root của recipe -> `InvalidInput`.
- Followup recipe: lần đầu mở một session riêng (agent = `default_root_agent`, hoặc `Primary` đầu tiên không phải recipe), ghi `followup_session_id`, prompt đầu là JSON `task_recipe_followup {recipe{id,version,params}, progress, artifacts}` + `followup`; các lần sau dùng lại session, prompt thường. Dùng chung cho followup xếp hàng (`settle.rs`) và followup sau khi Task kết thúc (`control.rs`). Session recipe không bao giờ nhận thêm lượt.
- Test chuyển (`tests/m9_recipes/`, 14 test): 9 test cũ (`agent_step_accepts_corrects_once...`, `playlist_compacts_transcripts...`, `stopped_recipe_followup_uses_one_separate_session...`, `recipe_waits_on_agent_rate_limit...`, `recipe_uses_the_shared_voice_job_budget...`, `cancelling_a_recipe_stops_the_active_tool...`, `read_only_recipe_step_replays...`, `mutating_recipe_step_is_not_replayed...`, và `a_recipe_missing_after_restart_is_not_resumed...` thay cho `a_pinned_recipe_version_missing...`) + `build_rejects_recipe_with_unknown_tool`, `build_rejects_recipe_with_unknown_subagent_and_duplicate_ids`, `recipe_alias_conflict_is_config_error`, `invalid_params_are_rejected_with_a_readable_validation_path`, `recipes_are_listed_and_their_roots_are_not_offered_as_task_roots`. 7 test inline của `recipe.rs` ở `src/recipe/tests.rs` (5 cũ + nén summary + root agent).
- Chỗ lệch so với test cũ:
  - `a_pinned_recipe_version_missing_after_restart_fails_with_a_stable_code` đổi: agent root nay do orchestrator tạo nên khi build lại không khai báo recipe thì agent không còn; recovery chặn run (`RECOVERY_BLOCKED`, "agent no longer configured") thay vì `Failed/RECIPE_VERSION_UNAVAILABLE`. Test mới khẳng định tool không chạy lại và Task không `Completed`. `RECIPE_VERSION_UNAVAILABLE` vẫn còn trong gateway (model `id@version` lệch) và có test đơn vị. Đổi recipe sang version mới sẽ ra `PROVIDER_CONFIG_CHANGED` (route đổi model).
  - `cancelling_a_recipe...`: khẳng định cũ "chỉ một tool bắt đầu" không còn đúng vì engine chạy các call ReadOnly của một batch song song; test khẳng định mọi tool đã bắt đầu đều bị dừng và không có tool nào chạy sau cancel.
  - `playlist_compacts...`: bỏ shell script `fake-yt-dlp`, `PlaylistTool` sinh output lớn trong tiến trình; nén được kiểm bằng việc recipe thấy `<conversation_summary>` trong transcript (không còn `summary_requests` của gateway giả vì provider `recipe` tự trả tóm tắt cố định cho yêu cầu nén, không gọi LLM).
  - Followup test: kiểm qua `detail().recipe`, `followup_session_id` và `sessions().history`, không có `run_kind`/`all_agents` (không port ở 16).
  - `TaskDetail.recipe` có, nhưng `Task` (get/list) không mang `recipe` (tránh đọc transcript cho mỗi Task trong list).
- Dependency: không thêm. Không sửa `config.rs`, `0001_init.sql`; `lib.rs` chỉ thêm khối `mod recipe` + `pub use`.
- Test không ổn định: `package orchestrator` xanh hai lần liên tiếp; `cancelling_a_recipe...` rớt một lần do đọc bộ đếm quá sớm, đã sửa bằng đợi 200ms.
- Giới hạn biết trước: nếu `submit` lượt followup đầu của recipe Task lỗi sau khi session riêng đã tạo, lần followup sau dùng session đó nhưng không kèm context recipe.
