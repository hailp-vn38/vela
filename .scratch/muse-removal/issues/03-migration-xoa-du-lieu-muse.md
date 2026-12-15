# 03: Migration xoá dữ liệu Muse

Status: resolved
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
## Answer

- Thêm `crates/vela-server/migrations/0155_remove_muse.sql`: xoá provider Muse (adapter `muse`, `gateway_binding` `pool:muse` hoặc `account:<key muse>`), binding `database` trỏ tới provider đó, alias trỏ tới provider đó, binding `gateway` và alias có model ref `mu/%`, rồi `llm_gateway_models` và `llm_gateway_accounts` với `vendor = 'muse'`.
- Migration chạy với `foreign_keys` tắt (`database/mod.rs`), nên `CASCADE` và `SET NULL` không tự chạy. SQL làm tay từng FK: `speaker_enrollment_drafts.provider_id` đặt NULL; `speaker_voiceprints` xoá dòng trỏ tới provider Muse.
- Lệch so với ticket: `speaker_voiceprints.provider_id` không còn FK từ `0017_builtin_speaker_identification.sql` (ticket dựa trên 0009). Vẫn làm theo điều kiện "nếu có thì xoá". `template_provider_bindings` bị xoá thay vì đặt NULL, vì CHECK ở 0153 không cho `database` binding rỗng.
- Thêm test `remove_muse_migration_deletes_muse_rows_only` trong `crates/vela-server/src/database/muse_removal_tests.rs` (đăng ký bằng 2 dòng trong `database/mod.rs`). Fixture dựng theo schema 0154 có dữ liệu Muse và dữ liệu Gemini, chạy migrator tới 0154, seed, rồi chạy migrator đầy đủ. Kiểm tra: không còn dòng Muse, dữ liệu Gemini còn nguyên, `pragma_foreign_key_check` trống.
- Không đổi: `CHECK (vendor IN … 'muse')`, migration 0139/0140/0152, mã legacy, `agent_settings.json`, `tool_operations`, `llm_gateway_migration/legacy.rs`.

Test đã chạy:
- `scripts/agent-test.sh targeted remove_muse vela-server`: đỏ trước khi có migration (lỗi đúng: provider `muse_*` còn tồn tại), xanh sau khi thêm migration.
- `scripts/agent-test.sh targeted llm_gateway_migration vela-server`: PASS, 18 test.
- `scripts/agent-test.sh targeted database_bootstrap vela-server`: PASS, 12 test.
- `scripts/agent-test.sh package vela-server`: PASS (876s).

Chưa làm / chưa kiểm chứng:
- Chưa chạy trên DB thật của người dùng; chỉ kiểm chứng trên DB fixture.
- `llm_usage_hourly` và `inference_api_usage_hourly` còn dòng lịch sử có model `mu/…`. Ticket không nêu, nên giữ nguyên.
- `speaker_quick_captures.provider_id` không có FK, không xử lý.
- Chưa chạy `scripts/agent-test.sh full`, chưa chạy clippy.

## Comments
