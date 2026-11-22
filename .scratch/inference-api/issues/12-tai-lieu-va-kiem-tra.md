# 12: Tài liệu, e2e và kiểm tra toàn luồng

Status: ready-for-agent

**What to build:** Người vận hành đọc một tài liệu là bật được Inference API và kết nối được client. Toàn bộ luồng được kiểm trên server thật với OpenAI SDK chính thức. ADR 0160 chuyển sang Accepted.

Xem spec: [Tài liệu](../spec.md#tài-liệu), [Gate](../spec.md#gate).

**Blocked by:** 07, 08, 10, 11

## Chi tiết

- `docs/api/inference-api.md` (tiếng Việt), gồm:
  - bật bằng config;
  - tạo key trên Admin Web;
  - API Model Id và alias, quy tắc resolve;
  - ví dụ `curl`, Python (`openai` SDK, `base_url`) và Node (`baseURL`) cho chat stream, responses stream, tool call;
  - bảng lỗi;
  - các giới hạn của bản này (không ảnh, Responses stateless, không failover giữa pool, key toàn quyền);
  - lưu ý bảo mật: key có toàn quyền trên quota pool, thu hồi khi lộ.
- `config.example.toml` và các config mẫu Docker có `api.inference_api_enabled = false` kèm comment.
- `docs/api/00-all-apis.postman_collection.json`: nhóm "Inference API" (biến `{{inference_api_key}}`) và "Admin · Inference API".
- Playwright trong `apps/admin-web/e2e/`, theo mẫu `system-navigation.spec.ts`: từ sidebar mở được ba trang Inference API.
- ADR 0160: `Status: Accepted, <ngày>`. Spec: `Status: resolved`. Mọi ticket: `Status: resolved`.

## Kiểm tra thủ công (ghi kết quả vào Comments)

1. Bật `inference_api_enabled`, chạy server và admin-web.
2. Trang Tổng quan: trạng thái Bật, model hiện đủ. Đặt alias `smart`.
3. Trang Keys: tạo key, copy secret; modal không đóng được trước khi tick.
4. Gọi `curl $BASE/v1/models` với key: có cả model id và `smart`.
5. Gọi bằng OpenAI Python SDK:
   - `chat.completions.create(model="smart", stream=True)`;
   - một lượt tool call;
   - `responses.create(stream=True)`.
6. Ngắt client giữa stream (Ctrl+C), xác nhận usage chỉ tăng 1 request (C2).
7. Tắt Pool Model ở trang Providers chung, xác nhận nó biến mất khỏi `/v1/models` (C5).
8. Trang Usage: thấy số liệu theo key và model, lọc theo key được.
9. Thu hồi key, xác nhận request kế tiếp nhận 401 (C4).

## Acceptance

- [ ] Tài liệu, config mẫu và Postman cập nhật.
- [ ] `scripts/agent-test.sh web e2e` pass.
- [ ] `scripts/agent-test.sh package vela-server` rồi `full` pass.
- [ ] Chín bước kiểm tra thủ công đạt, ghi vào Comments.
- [ ] ADR, spec và ticket chuyển trạng thái.

## Comments
