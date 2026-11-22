# ADR 0160 — Inference API: mở Pool Model cho client ngoài theo wire format OpenAI

Status: Accepted, 2026-11-22. End-to-end verification with the official SDKs is still open; see `.scratch/inference-api/open-issues.md`.
Keeps: [ADR 0051](0051-separate-authenticated-admin-api.md) và [ADR 0141](0141-admin-password-login-and-signed-web-tokens.md) (Admin API và Admin Web Token không đổi; Inference API có credential riêng), [ADR 0152](0152-llm-usage-ledger-hourly-aggregates.md) (ledger chỉ lưu metadata, gộp theo giờ), [ADR 0156](0156-gateway-call-owns-refresh-and-failover.md) (Gateway Call vẫn là chủ duy nhất của refresh và failover trong pool).

## Context

Pool Model của Internal LLM Gateway là một row `providers` với adapter `llm_gateway`, mang `gateway_binding`, `model` và tham số mặc định. Hiện chỉ có thành phần bên trong server dùng được nó: voice, job, wiki chat, memory. Muốn gọi cùng các pool account từ công cụ bên ngoài (OpenAI SDK, Cursor, LangChain, script), người dùng không có đường nào: không có endpoint công khai, không có credential cho máy, và không có cách đặt tên model ổn định.

Hệ sinh thái client gần như đều nói wire format của OpenAI (Chat Completions, và ngày càng nhiều Responses). Gateway đã có sẵn phép dịch theo chiều ra: `wire_openai.rs` (Chat Completions) và `wire_codex.rs` (Responses).

Hai ràng buộc từ code hiện có:

- `LlmRequest` chỉ có `messages`, `tools`, `usage_source`. Tham số sinh (`max_tokens`, `temperature`, `reasoning_effort`) nằm trong config của Pool Model, nên client không thể chỉnh theo từng request.
- `llm_usage_hourly` gộp theo provider, model, source; không có chiều theo người gọi.

## Decision

1. **Tên tính năng là Inference API, không mang tên vendor.** Module, bảng, config, URL và UI dùng `inference_api` / `inference-api`. Tên OpenAI chỉ xuất hiện ở tầng wire format: `translate/openai_chat.rs`, `translate/openai_responses.rs`. Thêm wire format khác sau này (ví dụ Anthropic Messages) là thêm một translator, không đổi tên tính năng.

2. **Bề mặt công khai, mount tại `/v1` trên cùng server, tắt mặc định** (`api.inference_api_enabled = false`):
   - `POST /v1/chat/completions`, stream và không stream, có tool calls.
   - `POST /v1/responses`, **chỉ dạng stateless**: từ chối `previous_response_id` và `store: true`.
   - `GET /v1/models`, `GET /v1/models/{id}`.
   - Không gắn CORS; client là server-to-server.

3. **Credential là Inference API Key, tách khỏi Admin Web Token.**
   - Dạng `vela-sk-` + 32 byte ngẫu nhiên, base64url. Chỉ trả về một lần khi tạo.
   - SQLite lưu SHA-256 của key và một prefix để hiển thị. Không dùng PBKDF2 như Admin Password: key có entropy cao và được kiểm ở mỗi request.
   - Key có toàn quyền trên mọi model đang lộ ra. Không có phạm vi theo model, không có rate limit theo key ở bản này.
   - Key bị tắt hoặc thu hồi bị từ chối ngay từ request kế tiếp: cache trong RAM được làm mới khi Admin sửa key.

4. **API Model Id có dạng `<vendor>/<model>`**, với `vendor` là `GatewayVendor::as_str()` (ví dụ `anthropic/claude-sonnet-4.5`).
   - Tên trần được chấp nhận khi khớp đúng một Pool Model; khớp nhiều thì trả `ambiguous_model` kèm danh sách id.
   - Admin đặt được **API Model Alias** unique cho một Pool Model, lưu ở bảng riêng `inference_api_aliases` để không đụng `deny_unknown_fields` của `LlmGatewayConfig`.
   - Một alias trỏ tới một Pool Model. **Không failover giữa các pool.** Failover trong pool vẫn do Gateway Call lo.
   - Chỉ Pool Model đang bật, binding `pool:<vendor>`, có tag `chat` mới lộ ra. Binding `account:<key>` không lộ ra ở bản này.

5. **Một deep module `services::inference_api::InferenceApi`.** Interface gồm `authenticate`, `models`, `resolve`, `run`, `invalidate_keys`. Lấy provider (snapshot, `acquire_until`), giữ lease, ghi usage theo key là việc bên trong; handler HTTP chỉ dịch format. `run` trả `InferenceStream`, stream này sở hữu lease và ghi usage đúng một lần khi kết thúc hoặc bị drop.

6. **Translator là hàm thuần, stream và không stream dùng chung encoder.** Mỗi wire format có `decode(body) -> (model_id, LlmRequest, options)` và `Encoder` (`push(LlmEvent)`, `fail`, `finish`). Response không stream là kết quả gộp từ cùng encoder.

7. **Tham số theo request đi qua `LlmRequest.generation`** (`GenerationOverrides`). `GatewayHttpProvider` và `ConfiguredOpenAiLlm` gộp override với config của Pool Model **một lần**, kẹp theo `valid_generation_bounds`, trước khi gọi wire. Các wire adapter không đổi.

8. **Lỗi theo C3:** trước byte đầu tiên, lỗi là HTTP status cùng body `{"error":{"message","type","code","param"}}`. Sau byte đầu tiên, lỗi được báo trong stream (chunk lỗi rồi `[DONE]` với Chat Completions, `response.failed` với Responses). Quy tắc này khớp Committed Attempt.

9. **Usage theo key ở bảng riêng `inference_api_usage_hourly`**, khoá `(api_key_id, model_id, hour_start)`, cùng các cột đếm như `llm_usage_hourly`. Ledger theo provider vẫn ghi như cũ với `UsageSource::InferenceApi`. Phần batch và flush của `LlmUsageLedger` được làm generic để cả hai ledger dùng chung.

10. **Catalog tự phát hiện thay đổi.** `InferenceApi` giữ snapshot catalog trong RAM và kiểm một version rẻ (`MAX(revision)`, `MAX(updated_at)`, `COUNT(*)` trên `providers WHERE type='llm'` cộng version của alias) trước khi dùng. Vì vậy Pool Model bị sửa, tắt hay xoá qua trang Providers chung cũng không bị trả về.

11. **Admin API mới dưới `/api/admin/inference-api/*`** (status, keys, models/alias, usage), dùng auth admin có sẵn và ghi Admin Audit Event cho mọi mutation. Admin Web có mục "Inference API" trong nhóm Infrastructure.

## Considered Options

- **Đặt tên theo OpenAI (`openai_compat`):** đúng với bản đầu, nhưng gắn tính năng với một vendor và phải đổi tên khi thêm wire format khác.
- **Dùng lại Admin Web Token cho `/v1`:** không có credential riêng cho máy, token hết hạn sau 7 ngày, và lộ token ra script đồng nghĩa lộ quyền admin.
- **Mỗi alias trỏ tới danh sách Pool Model để failover giữa các pool:** hữu ích, nhưng cần quy tắc riêng về Committed Attempt giữa nhiều Gateway Call. Để sau.
- **Thêm cột `api_key_id` vào `llm_usage_hourly`:** phải truyền danh tính người gọi xuyên qua `MeteredLlm` và mọi provider, và đổi khoá chính của một bảng đang dùng.
- **Responses có trạng thái (`store`, `previous_response_id`):** cần lưu hội thoại, trái với ledger chỉ có metadata (ADR 0152).
- **Kẹp tham số trong từng wire adapter:** luật kẹp rải ra năm chỗ.
- **Hook reload catalog ở handler admin pools:** bỏ sót mutation qua trang Providers chung.

## Consequences

- Thêm migration `0146_inference_api.sql` (ba bảng), config `api.inference_api_enabled`, một nhóm route `/v1` và một nhóm Admin API.
- `LlmRequest` có thêm field `generation`; mọi chỗ dựng `LlmRequest` truyền `None` hoặc dùng `Default`.
- `request_snapshot` được tách khỏi diagnostics thành hàm dùng chung trong `services::provider`.
- `UsageSource` có thêm `InferenceApi`.
- Khi bật, mọi ai có Inference API Key đều dùng được quota của các pool account. Admin chịu trách nhiệm phát và thu hồi key; trang Usage cho thấy ai dùng bao nhiêu.
- `GLOSSARY.md` và `CONTEXT.md` có thêm Inference API, Inference API Key, API Model Id, API Model Alias.
- Spec và ticket: `.scratch/inference-api/`.
