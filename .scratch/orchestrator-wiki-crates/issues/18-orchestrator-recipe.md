# 18: `orchestrator`: recipe

Status: ready-for-agent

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

- [ ] 9 test recipe cũ có mặt và xanh.
- [ ] `RecipeProviderRuntime` không có trong export public (`public_api.rs` không dùng được nó).
- [ ] `scripts/agent-test.sh package orchestrator` xanh.

## Comments
