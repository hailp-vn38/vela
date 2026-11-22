# 05: API Model Alias và resolve model

Status: resolved

**What to build:** Admin đặt hoặc xoá API Model Alias cho một Pool Model và xem catalog đầy đủ qua Admin API. `InferenceApi::resolve` nhận alias, `vendor/model` hoặc tên trần. `GET /v1/models` có thêm entry theo alias, `GET /v1/models/{id}` trả một model.

Xem spec: [Quyết định đã chốt](../spec.md#quyết-định-đã-chốt), [Deep module](../spec.md#deep-module-servicesinference_api), [Admin API](../spec.md#admin-api-appadmininference_api).

**Blocked by:** 04

## Chi tiết

- DB `src/database/inference_api/aliases.rs`: set (upsert theo `provider_id`, kiểm unique alias), delete. Ghi audit resource `inference_api_alias`, action `set`/`delete`.
- Validate alias:
  - khớp `^[a-z0-9][a-z0-9._-]{0,63}$`;
  - không trùng một API Model Id đang có (so với catalog hiện tại);
  - không trùng alias khác.
  - Sai định dạng thì 422 `invalid_alias`; trùng thì 409 `alias_conflict`.
- Catalog: version gồm thêm `MAX(created_at)` và `COUNT(*)` của `inference_api_aliases`; mutation alias không cần hook.
- `resolve(model_id)`:
  1. alias khớp chính xác;
  2. `vendor/model` khớp chính xác (vendor theo `GatewayVendor::as_str()`);
  3. tên trần khớp đúng một model.
  - Nhiều model thì `AmbiguousModel(ids sắp xếp)`, không có thì `ModelNotFound`. So khớp phân biệt hoa thường như model id gốc; alias luôn lowercase.
- `ApiModel` mang `model_id`, `alias`, `vendor`, `provider_id`, `provider_key`, `revision`, `display_name`, `tags`, `created_at`.
- `/v1/models`: thêm entry `id = alias`, `owned_by = vendor`. `/v1/models/{*id}` dùng `resolve`, 404 `model_not_found` hoặc 400 `ambiguous_model` theo bảng lỗi.
- Admin: `GET /models` (`ApiModelView`), `PUT/DELETE /models/{provider_key}/alias`. `provider_key` không thuộc catalog thì 404 `model_not_found`.

## Acceptance

- [ ] Unit test `resolve` trên `InferenceApi` với dữ liệu seed: alias, `vendor/model`, tên trần duy nhất, tên trần có ở hai pool (ambiguous, message liệt kê đủ id), không có.
- [ ] `GET /v1/models/anthropic/claude-x` (id có `/`) trả đúng model; `GET /v1/models/<alias>` trả entry alias.
- [ ] Đặt alias trùng alias khác 409; alias trùng API Model Id 422 `invalid_alias` (alias không được chứa `/`, nên không thể trùng `vendor/model`); alias sai định dạng 422; Pool Model bị xoá thì alias biến mất (ON DELETE CASCADE) và catalog không còn entry đó.
- [ ] Audit có event set/delete alias.
- [ ] `scripts/agent-test.sh targeted inference_api vela-server` pass.

## Comments
