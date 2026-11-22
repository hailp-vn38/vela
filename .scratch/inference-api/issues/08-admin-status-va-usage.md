# 08: Admin API trạng thái và usage

Status: ready-for-agent

**What to build:** Admin Web đọc được trạng thái Inference API và usage theo key, theo model trong 24h, 7 ngày, 30 ngày.

Xem spec: [Admin API](../spec.md#admin-api-appadmininference_api).

**Blocked by:** 06

## Chi tiết

- `GET /api/admin/inference-api/status` trả:
  - `enabled`: giá trị config hiệu lực;
  - `base_path`: `"/v1"`;
  - `key_count`: số key `enabled` và chưa thu hồi;
  - `model_count`: số API Model Id trong catalog, không tính alias.
- `GET /api/admin/inference-api/usage?range=&bucket=&key_id=`:
  - `range`: `24h|7d|30d`, mặc định `24h`;
  - `bucket`: `hour|day`, mặc định `hour` cho `24h`, `day` cho range còn lại. `bucket=hour` với `30d` thì 422 `invalid_bucket`.
  - `key_id` là tuỳ chọn; key không tồn tại thì 404.
- Response `{usage:{range, bucket, totals, series:[{bucket_start, ...counts}], by_key:[{api_key_id, name, revoked, ...counts}], by_model:[{model_id, ...counts}]}}`:
  - `series` có đủ mọi bucket trong khoảng, bucket trống thì là 0, để biểu đồ không bị hở;
  - `by_key` và `by_model` sắp giảm dần theo tổng token.
- Query đặt trong `src/database/inference_api/usage.rs`. Tham chiếu cách gộp theo ngày và lấp bucket ở endpoint `llm-usage` hiện có (`app/admin` route `/api/admin/llm-usage`).
- Đọc usage gồm cả phần ledger chưa flush: gọi flush trước khi query, hoặc dùng cùng cơ chế endpoint `llm-usage` đang dùng.

## Acceptance

- [ ] Test HTTP: sau vài request `/v1` bằng hai key trên hai model, `totals`, `by_key`, `by_model` khớp; lọc `key_id` chỉ còn số của key đó.
- [ ] `series` của `24h/hour` có 24 phần tử, `7d/day` có 7.
- [ ] Key đã thu hồi vẫn có trong `by_key` với `revoked: true`.
- [ ] `status` phản ánh đúng cờ config (test với cả hai giá trị), số key và số model.
- [ ] `scripts/agent-test.sh targeted inference_api vela-server` pass.

## Comments
