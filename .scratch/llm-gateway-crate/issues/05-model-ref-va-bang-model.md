# 05: `ModelRef` và bảng `llm_gateway_models`

Status: ready-for-agent

**What to build:** Kiểu `ModelRef` (`<mã>/<model>[@<account>]`) và danh mục model `GatewayModels` trong crate, đọc và ghi bảng `llm_gateway_models`. Facade `Gateway` nhận `ModelRef` và tự lấy `CallOptions` từ danh mục.

Xem spec: [Model ref](../spec.md#model-ref), [Danh mục model](../spec.md#danh-mục-model-llm_gateway_models-crate-sở-hữu). Invariant G2, G5.

**Blocked by:** 03, 04

## Chi tiết

- `ModelRef::parse`, `Display`, `binding()`. Bảng mã: `cc`, `cx`, `gm`, `gh`, `mu`. Nhận cả tên dài `GatewayVendor::as_str()`.
- Migration tạo bảng `llm_gateway_models` (lấy số kế tiếp trong `crates/vela-server/migrations`). Chưa chuyển dữ liệu; việc đó thuộc issue 08.
- `GatewayModels`: `list`, `get(model_ref)`, `create`, `update`, `delete`, kiểm tags bằng `llm-types`. Kiểm `options_json` theo vendor: Muse chỉ nhận `account_concurrency` trong khoảng 1–8.
- `Gateway::open_chat(&ModelRef, …)`: model không có hoặc đang tắt thì trả `Rejected` và log `warn` (G5). Có `@account` thì kiểm vendor của tài khoản.

## Acceptance

- [ ] `g2_model_ref_round_trip`: `CX/gpt-6-luna` và `openai_codex/gpt-6-luna` đều ra `cx/gpt-6-luna`.
- [ ] `g2_model_keeps_case_and_inner_slash`: `gm/models/Gemini-3-Pro` giữ nguyên phần `models/Gemini-3-Pro`.
- [ ] Parse lỗi khi: vendor lạ, model rỗng, có khoảng trắng, `@` rỗng.
- [ ] `g5_unknown_model_is_rejected_without_upstream_call`.
- [ ] `g5_account_vendor_mismatch_is_rejected`.
- [ ] `scripts/agent-test.sh package llm-gateway` pass.

## Comments
- Vị trí file: `ModelRef` nằm ở `crates/llm-gateway/src/model_ref.rs`. `GatewayModels` nằm ở `src/catalog/` (SQL ở `src/store/models.rs`). Không đặt trong thư mục `models/` vì `.gitignore` dòng 14 (`models/`) bỏ qua mọi thư mục tên `models`, file sẽ không vào commit. Tên `catalog` khớp cụm "repo + catalog" của spec.
- Lệch khỏi chữ ký spec: `open_chat(&self, model: &ModelRef, request: &LlmRequest)` không nhận `opts`. Facade tự đọc `llm_gateway_models` và dựng `CallOptions` (`CallOptions::from_model`), đúng câu "tự lấy CallOptions từ danh mục" của ticket. Chữ ký spec có `opts` để chứa override, nhưng phần override chưa làm (xem dưới).
- Đường binding cũ đổi tên thành `open_chat_on_binding(&GatewayBinding, request, &CallOptions)` và giữ cho `GatewayHttpProvider` ở vela-server tới ticket 06. Lý do: provider đó lấy model từ config và bảng `providers`, nên nếu gate qua catalog thì mọi lời gọi của nó bị từ chối cho tới khi ticket 08 điền bảng. Các chỗ gọi chỉ đổi tên, không đổi logic: `vela-server/src/providers/llm/gateway/provider/chat.rs`, `facade_tests.rs` (G1), `llm-gateway/src/wire/tests/mod.rs`. Ticket 06 chuyển sang `open_chat(&ModelRef)` rồi gỡ đường cũ.
- `Gateway::new(leases, read_timeout)` giữ chữ ký. `Gateway` lấy pool từ `leases.pool` để dựng `GatewayModels`. Mỗi lời gọi đọc một dòng theo `model_ref`, không cache, vì tắt model phải có hiệu lực ngay.
- Chưa làm trên đường ModelRef, cần quyết định ở ticket 06 (không sửa ở đây):
  - `strict_completion`: `services/task_flow/model_gateway/route.rs:76` gọi `open(..., true)`, và đây là đường chạy thật của agent. Đường ModelRef đặt `false` cố định. Trước khi route chuyển sang `open_chat(&ModelRef)`, ticket 06 phải thêm đầu vào strict.
  - Override theo request (`LlmRequest.generation`): `route.rs` ghi đè `max_tokens`, `reasoning_effort`, `temperature_percent` từ `generation`. Clamp theo `context_limit_tokens` nằm ở `effective_generation` của vela-server, mà crate không được phụ thuộc (G3). Facade hiện bỏ qua `generation`.
  - Timeout của model (`first_byte_ms`, `idle_ms`, `max_total_ms`) chưa vào facade. Read timeout vẫn do `Gateway::new` quyết định. Ticket 06 cần chọn: một `Gateway` cho mỗi model, hay timeout theo từng lời gọi.
  - `force_reasoning` (đặt `reasoning_effort = medium` khi chưa có giá trị) ở `providers/llm/gateway/provider/chat.rs`, không ở facade.
- `vision` vẫn nhận `&GatewayBinding` và `CallOptions`, không đổi (ticket không yêu cầu).
- `open_chat(&ModelRef)` với `mu/...` trả `Rejected` vì `adapter_for(Muse)` không có. Theo spec, Muse đi qua `MuseProvider` ở vela-server.
- Ref có `@account` khác vendor: `ensure_bound_vendor` có sẵn chặn trước khi lease (`refused_before_lease`). Log warn có sẵn chỉ nêu account key và vendor, không có model ref. G5 chỉ yêu cầu model ref trong log cho model thiếu hoặc tắt, và phần đó đã có.
- Migration `0152_llm_gateway_models.sql`: cột khớp spec. Thêm CHECK: `vendor` thuộc 5 tên vendor (`as_str`); `enabled` là 0/1; `model`, `display_name` 1 đến 256 ký tự; `max_tokens`, `context_limit_tokens` và các `*_ms` lớn hơn 0; `temperature_percent` từ 0 đến 200. Không chuyển dữ liệu (ticket 08).
- `TEST_SCHEMA` (`src/tests.rs`) có bản sao `llm_gateway_models` với cùng DDL, chỉ bỏ `IF NOT EXISTS` và comment. Hai bên đã đồng bộ; khi đổi bảng phải sửa cả hai.
- Không có trường `model` riêng trong Rust: tên upstream là `model_ref.model()`. Cột `vendor` và `model` được ghi từ model ref khi insert hoặc update.
- Validation ngoài danh sách ticket (cần để ghi dữ liệu hợp lệ): tag đổi về tên chuẩn qua `LlmCapabilityTag::parse` rồi `as_str` (ví dụ `tts` thành `audio`), tag lạ là `ValidationFailed`. Model ref có `@account` không được lưu. `options_json`: Muse chỉ nhận `account_concurrency` là số nguyên 1 đến 8; vendor khác không nhận option nào, nên có `options_json` là `ValidationFailed` (ticket không nói rõ vendor khác).
- Lỗi CRUD dùng lại enum có sẵn: `ValidationFailed` (vi phạm UNIQUE/CHECK hoặc dữ liệu sai), `PoolModelNotFound` (không có dòng; tên cũ, ticket 07 có thể đổi), `DatabaseUnavailable` (không có pool hoặc lỗi DB).
- `ModelRef::parse`: vendor nhận mã hoặc tên dài, không phân biệt hoa thường, không cắt khoảng trắng. Model giữ nguyên hoa thường và `/`, tối đa 256 ký tự, không có khoảng trắng. Account dùng `valid_account_key`. Lỗi là `ModelRefError`.
- Test mới: `tests/model_ref.rs` (4), `tests/models.rs` (4), `tests/model_gate.rs` (3 G5 và 1 mapping). `package llm-gateway`: 69 pass. `g1_facade_request_matches_provider_request` ở vela-server pass sau khi đổi tên.
- Đã có trước ticket này, không sửa: cảnh báo `private_interfaces` về `CredentialFingerprint` ở `leases/mod.rs:49`.

### Review llm-gateway-crate (đợt sửa lỗi review)

- **Kiểm danh mục trong crate.** `GatewayModels::served(&ModelRef)` là chỗ duy nhất quyết định "dòng có được phục vụ không" (có, bật, đọc được). Facade và `GatewayLlmProvider` (đường Muse) cùng dùng hàm này, nên cảnh báo `llm_gateway_model_refused` luôn nêu model ref.
- **Accessor mới.** `GatewayLeases::models()` trả `GatewayModels` trên cùng pool; `vela-server` dùng nó để dựng catalog cho đường Muse.
