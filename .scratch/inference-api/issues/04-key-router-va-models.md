# 04: Inference API Key, router /v1 và danh sách model

Status: ready-for-agent

**What to build:** Lát cắt dọc đầu tiên. Admin tạo, đổi tên, tắt và thu hồi Inference API Key qua Admin API. Khi `api.inference_api_enabled` bật, client gọi `GET /v1/models` bằng key đó và nhận danh sách API Model Id của các Pool Model đang lộ ra. Catalog tự thấy thay đổi của Pool Model (C5).

Xem spec: [Dữ liệu](../spec.md#dữ-liệu-migration-0146_inference_apisql-forward-only), [Deep module](../spec.md#deep-module-servicesinference_api), [Lớp HTTP](../spec.md#lớp-http-appinference_api), [Admin API](../spec.md#admin-api-appadmininference_api).

**Blocked by:** —

## Chi tiết

**Migration và DB**
- `crates/vela-server/migrations/0146_inference_api.sql`: cả ba bảng `inference_api_keys`, `inference_api_aliases`, `inference_api_usage_hourly` theo spec, kèm index `inference_api_keys(key_hash)`.
- `src/database/inference_api/`: list (ẩn hoặc hiện key đã thu hồi), insert, update có kiểm revision, revoke. Mỗi mutation ghi `database::audit::audit` (resource `inference_api_key`) trong cùng transaction, theo `database/identity/agents.rs`.
- Xác nhận Database Backup Bundle bỏ qua ba bảng mới (xem nơi liệt kê bảng của backup; nếu dùng danh sách cho phép thì không cần sửa, nếu danh sách loại trừ thì thêm vào).

**Config**
- `api.inference_api_enabled: bool`, mặc định `false`, ghi đè được bằng biến môi trường theo cách các field `api.*` khác đang làm. Thêm vào `config.example.toml` với comment một dòng.

**Module `src/services/inference_api/`**
- `InferenceApi` theo interface trong spec; ticket này hiện thực `authenticate`, `models`, `invalidate_keys`. `resolve` và `run` để `todo!` sau feature flag hoặc chưa public.
- `keys`:
  - sinh key bằng `ring::rand::SystemRandom`;
  - hash bằng `sha2::Sha256` dạng hex;
  - cache `HashMap<hash, KeyEntry{id, enabled}>` sau `RwLock`, nạp lúc khởi động và khi `invalidate_keys()`;
  - ghi `last_used_at` nền, tối đa mỗi key một lần mỗi 60 giây.
- `catalog`:
  - đọc Pool Model qua `LlmGatewayHub::load_pool_models` (`services/llm_gateway/hub/pools.rs:541`, nâng lên `pub(crate)`);
  - lọc `enabled`, binding `pool:`, tag `chat`;
  - version rẻ theo spec, reload khi đổi;
  - không giữ lock khi await SQL.
- Đưa `Arc<InferenceApi>` vào `AppState` (`src/app/state.rs`) và dựng trong `wire_services`.

**HTTP `/v1`**
- `src/app/inference_api/{mod.rs, router.rs, auth.rs, error.rs, models.rs}`.
- Nest trong `src/app/mod.rs:153-162` khi `api.enabled && api.inference_api_enabled`.
- Layer: request_id (`app/admin/middleware.rs:72-82`), `DefaultBodyLimit::max(4 * 1024 * 1024)`, auth.
- `error.rs` hiện thực bảng lỗi trong spec (body OpenAI), có `x-request-id`.
- `GET /v1/models`: `{object:"list", data:[...]}`. Ở ticket này chỉ có entry theo API Model Id; ticket 05 thêm alias.

**Admin API**
- `src/app/admin/inference_api/{mod.rs, keys.rs}`, merge vào `app/admin/router.rs`.
- Route: `GET/POST /keys`, `PATCH/DELETE /keys/{id}`. PATCH theo `expected` (If-Match) như `llm_gateway/pools.rs`.
- Sau commit gọi `invalidate_keys()`.
- POST trả secret đúng một lần (C7).

## Acceptance

- [ ] Cờ tắt: `GET /v1/models` trả 404. Cờ bật: thiếu key, sai key, hai header `Authorization` đều 401 `invalid_api_key` với body đúng dạng OpenAI.
- [ ] Tạo key qua Admin API, dùng key đó gọi `/v1/models` được 200; danh sách chỉ có Pool Model enabled, binding pool, có tag `chat`.
- [ ] C4: PATCH `enabled:false` hoặc DELETE xong thì request kế tiếp với key đó 401.
- [ ] C5: tắt Pool Model bằng `UPDATE providers` trực tiếp (không qua Admin API gateway) thì lần gọi `/v1/models` kế tiếp không còn model đó.
- [ ] C7: GET `/keys` không có `secret` hay `key_hash`; audit event của create không chứa secret; `Debug` của struct key không in secret.
- [ ] PATCH sai revision 409; PATCH key đã thu hồi 409 `key_revoked`; DELETE lần hai 204.
- [ ] Test theo mẫu `src/app/admin/llm_gateway/tests.rs` (SQLite tạm, `router_with_state` trên `127.0.0.1:0`).
- [ ] `scripts/agent-test.sh targeted inference_api vela-server` pass; `package vela-server` build sạch.

## Comments
