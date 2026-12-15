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

- [ ] Client gửi `cx/gpt-6-luna`, `openai_codex/gpt-6-luna` hoặc alias đều gọi cùng một model.
- [ ] `GET /v1/models` trả id dạng chuẩn.
- [ ] Tạo, sửa, tắt, xoá model trong admin. Model tắt biến khỏi catalog Inference API và catalog agent.
- [ ] `scripts/agent-test.sh targeted inference_api vela-server`, `package vela-server`, `web test`, `web typecheck` pass.

## Comments
