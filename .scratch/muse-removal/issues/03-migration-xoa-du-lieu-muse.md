# 03: Migration xoá dữ liệu Muse

Status: ready-for-agent
Type: task
Blocked by: none

Spec: [muse-removal](../spec.md)

Làm ticket này đầu tiên. Migration chỉ xoá dữ liệu nên chạy được khi code Muse vẫn còn.

## Việc cần làm

Thêm `crates/vela-server/migrations/0155_remove_muse.sql`, đánh số kế tiếp số mới nhất lúc làm. Migration này làm theo thứ tự:

1. Xác định các provider Muse: dòng `providers` có `gateway_binding` (trong `config_json`) là `pool:muse` hoặc `account:<key của tài khoản muse>`, và dòng có `adapter = 'muse'` nếu còn sót.
2. Gỡ tham chiếu tới các provider đó trước khi xoá. Một số FK là `ON DELETE RESTRICT` nên xoá thẳng sẽ lỗi:
   - `template_provider_bindings.provider_id` (RESTRICT, cho phép NULL, xem 0153): đặt `provider_id = NULL` để binding về mặc định, hoặc xoá binding nếu bảng không cho binding rỗng. Đọc 0153 để chọn đúng.
   - `speaker_voiceprints.provider_id` (RESTRICT, NOT NULL, xem 0009): provider Muse không phải provider embedding, nên bình thường không có dòng nào. Nếu có thì xoá dòng đó.
   - Grep `REFERENCES providers` trong toàn bộ `migrations/` để chắc không sót bảng nào khác.
   - `inference_api_aliases` là `ON DELETE CASCADE`, tự xoá theo.
3. Xoá các provider Muse.
4. Xoá `template_provider_bindings` và `inference_api_aliases` có model ref bắt đầu bằng `mu/`.
5. Xoá `llm_gateway_models` và `llm_gateway_accounts` với `vendor = 'muse'`.

Không làm trong ticket này:

- Settings của sub-agent (`cloud_worker`, `muse_task`): chúng nằm trong file `agent_settings.json`, không nằm trong DB. Ticket 01 lo phần này.
- `tool_operations` của orchestrator: operation `muse_task:%` dở dang sẽ bị vòng `sweep_stale_tool_operations` hiện có chuyển sang `expired` khi quá deadline. Không thêm migration vào `crates/orchestrator/migrations`.
- `llm_gateway_migration/legacy.rs`: ticket 04 sửa, vì enum mất biến thể `Muse` ở đó.

Giữ nguyên `CHECK (vendor IN (… 'muse'))`, các migration cũ 0139/0140/0152 và mã migrate dữ liệu legacy.

## Kiểm tra

- Test migration với một DB fixture có đủ dữ liệu Muse: tài khoản, model, provider `pool:muse` và `account:<key>`, binding template trỏ tới provider Muse, alias `mu/…`. Sau migration phải không còn dòng Muse nào và không binding nào trỏ tới provider đã xoá. Dữ liệu của vendor khác phải còn nguyên.
## Comments
