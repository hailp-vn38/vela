# 07: Inference API và admin dùng danh mục model

Status: ready-for-agent

**What to build:** Inference API liệt kê và gọi model theo model ref. Admin quản lý model gateway qua `llm_gateway_models` thay vì qua bảng `providers`.

Xem spec: [Inference API](../spec.md#inference-api), [Admin](../spec.md#admin). Invariant G2, G6.

**Blocked by:** 06

## Chi tiết

- `services/inference_api/catalog.rs`: đọc `GatewayModels`. `ApiModel.model_id` là dạng chuẩn. Phân tích `model` của client theo thứ tự: alias, rồi `ModelRef::parse`.
- Migration thêm cột `inference_api_aliases.model_ref TEXT NULL UNIQUE`, **giữ** `provider_id` để issue 08 còn dữ liệu mà ánh xạ. Code đọc và ghi alias theo `model_ref`. Issue 09 mới bỏ `provider_id` và FK.
- `app/admin/llm_gateway`: CRUD model, định danh theo `id` trên URL vì model ref có thể chứa `/`. Bỏ các endpoint pool model ghi vào bảng `providers`. `services/pool_models` thu gọn hoặc bỏ, tùy phần còn lại.
- Admin web: `LlmGatewayModelsPage.vue`, `LlmGatewayModelEditorPage.vue`, `api/llm-gateway.ts`, `api/types/llm-gateway.ts`, `InferenceApiPage.vue`. Form provider không còn adapter `llm_gateway` và trường `gateway_binding` của `openai`. Ô chọn LLM của agent có các mục `gateway:*`.

## Acceptance

- [x] Client gửi `cx/gpt-6-luna`, `openai_codex/gpt-6-luna` hoặc alias đều gọi cùng một model.
- [x] `GET /v1/models` trả id dạng chuẩn.
- [x] Tạo, sửa, tắt, xoá model trong admin. Model tắt biến khỏi catalog Inference API và catalog agent.
- [x] `scripts/agent-test.sh targeted inference_api vela-server`, `package vela-server`, `web test`, `web typecheck` pass.

## Comments

- Migration `0154_inference_api_alias_model_ref.sql` dựng lại `inference_api_aliases`, không chỉ `ADD COLUMN`. Lý do: SQLite không thêm cột UNIQUE bằng `ALTER`, và `provider_id NOT NULL` chặn ghi alias cho model không có dòng `providers`. Kết quả: `provider_id` thành NULL và giữ nguyên (issue 08 vẫn map được). `model_ref TEXT NULL UNIQUE REFERENCES llm_gateway_models(model_ref) ON DELETE CASCADE ON UPDATE CASCADE`, nên xoá hoặc đổi ref của model kéo theo alias. Issue 09 vẫn bỏ `provider_id` và FK như spec.
- Alias cũ chỉ có `provider_id` vẫn có `model_ref` NULL. Catalog và alias đọc theo `model_ref`, nên các alias này ẩn cho tới khi issue 08 điền `model_ref`.
- Gọi model vẫn đi qua lease của `ProviderRuntimeManager`, như code cũ với pool model. Khác biệt: key là `gateway:<model ref>`, không phải key của dòng `providers`. Dòng `llm_gateway_models` không có bản ghi `providers` nên snapshot dựng từ dòng: `gateway_model_snapshot` (`providers/gateway_model.rs`) với id là id của dòng, key `gateway:<ref>`, adapter `gateway`, `config_json` là `LlmGatewayConfig` (serde), và revision là băm của key và config. Revision đổi khi dòng đổi, nên sửa model tạo runtime mới. Registry dùng identity mới `ProviderIdentity::Gateway(key)`, tránh trùng với id của bảng `providers`. `acquire_gateway_until` là bản sao của `acquire_until`.
- Bên build: `providers/database_loader.rs::materialize_provider_from_artifacts` rẽ nhánh khi adapter là `gateway`, gọi `materialize_gateway_model`. Nó dựng `GatewayLlmProvider` (có meter nếu có), bọc `LlmRuntime::new_with_admission` với quota của registry, và đặt dưới key `gateway:<ref>`. Lease được giữ tới khi stream kết thúc (C1, test `c1_dropping_the_stream_returns_the_gateway_model_lease`).
- Busy: lease chỉ bị từ chối khi khởi tạo runtime cold và loader slot đang bận. Hot runtime cấp lease ngay, không kiểm capacity. Vì vậy test `c1_busy_gateway_model_is_rate_limited` giữ build của model A bằng `GatedMaterializer` và kiểm model B nhận `RateLimited`. Hàm `map_runtime_error` (Busy thành `RateLimited`, các lỗi khác thành `Unavailable`) và unit test cũ `busy_runtime_maps_to_rate_limited_and_other_runtime_errors_to_unavailable` được khôi phục.
- Test harness: `spawn_with` gắn runtime manager như code cũ. Test g2 `g2_every_spelling_of_a_model_calls_the_same_gateway_model` đếm 4 lần gọi tới provider và kiểm mọi cách viết đều resolve về cùng model id.
- Resolve theo đúng thứ tự spec: alias, rồi `ModelRef::parse`, rồi kiểm model có trong catalog (enabled và tag `chat`). Bỏ fallback theo tên trần và `AmbiguousModel`, vì spec không có. Ref có `@account` không được expose, trả `model_not_found`.
- Catalog không còn truy vấn version riêng. Mỗi request đọc `llm_gateway_models` và alias, băm toàn bộ dòng (Debug) để quyết định dùng lại snapshot. Chấp nhận vì danh mục nhỏ.
- Admin model: `POST /llm-gateway/models`, `PUT /llm-gateway/models/{id}`, `DELETE /llm-gateway/models/{id}`. `PUT` thay toàn bộ dòng, không `PATCH`, để form và toggle dùng chung một body. Bỏ các endpoint pool model ghi vào `providers`. Alias đổi sang `/inference-api/models/{id}/alias`.
- Chặn xoá model đang bị template bind (giữ `gateway_pool_model_in_use`). Kiểm tra và xoá không cùng transaction, nên có một khả năng race nhỏ.
- `services/pool_models` thu gọn còn phần đọc (tóm tắt vendor và pool detail). Bỏ `store.rs` và `tests.rs` cũ. Crate `llm-gateway` có `catalog/view.rs` với `GatewayModelView` và `GatewayModelRequest`, thay `GatewayPoolModelView`, `CreatePoolModelRequest`, `UpdatePoolModelPatch`. View không còn `template_usage_count`, nên UI bỏ cột "USED BY".
- Web: `npm ci --prefix apps/admin-web` không chạy được, vì lockfile nằm ở root (workspace), không có trong thư mục con. Đã chạy `npm ci` ở root của worktree (`node_modules` đã gitignore). Form model bỏ ô Gateway Binding, timeout và base URL. Trang pool detail vẫn bật, tắt, xoá, dùng API model row.
- `ProviderCreatePage` lọc adapter `llm_gateway` khỏi danh sách server trả về, vì server còn adapter đến issue 09. `supportsGatewayBinding` trong `ProviderFormModal` và `ProviderCreatePage` cố định `false`, nên trường `gateway_binding` của `openai` không hiện nữa. Các helper binding còn lại là code chết, xoá ở issue 09 cùng adapter. Test "Pool Model dropdown" của `ProviderCreatePage` bị xoá vì hành vi đã bỏ.
- Ràng buộc cho issue 08: backfill `model_ref` từ `provider_id`. Ở issue 07, `sync_orchestrator_from_state` làm mới catalog agent sau mỗi thay đổi model. Runtime `gateway:*` của background và knowledge vẫn chỉ dựng lúc khởi động (việc đã ghi ở ticket 06).
- Kết quả acceptance sau khi khôi phục lease (cây hiện tại, sau khi thêm test busy và test materialize):
  - Client gửi `cx/gpt-6-luna`, `openai_codex/gpt-6-luna`, `CX/…` hoặc alias gọi cùng model: PASS (`g2_every_spelling_of_a_model_calls_the_same_gateway_model`).
  - `GET /v1/models` trả id dạng chuẩn: PASS (`created_key_lists_only_enabled_chat_gateway_models`, `alias_resolves_and_is_listed_next_to_model_id`).
  - Tạo, sửa, tắt, xoá model trong admin, và model tắt biến khỏi catalog Inference API: PASS (`admin_llm_gateway_routes_and_provider_binding_lifecycle`, `alias_on_unexposed_model_is_404_and_delete_removes_it`, `c5_catalog_follows_direct_model_update`). Catalog agent chỉ lấy dòng enabled theo ticket 06 (`gateway_model_entries`).
  - Lease và admission: PASS (`c1_dropping_the_stream_returns_the_gateway_model_lease`, `c1_busy_gateway_model_is_rate_limited`, `busy_runtime_maps_to_rate_limited_and_other_runtime_errors_to_unavailable`).
  - Materialize gateway: PASS (`gateway_snapshot_materializes_its_llm_runtime_under_the_gateway_key`, `a_changed_row_gets_a_new_revision`).
