# Inference API

Status: ready-for-agent

Quyết định kiến trúc: [ADR 0160](../../docs/adr/0160-inference-api.md) (Accepted; kiểm tra end-to-end với SDK còn mở, xem [open-issues.md](open-issues.md)). Thuật ngữ: `GLOSSARY.md`, mục Internal LLM Gateway (Inference API, Inference API Key, API Model Id, API Model Alias, cùng Pool Model, Gateway Call, Committed Attempt đã có). Ticket: [issues/](issues/).

## Problem Statement

Admin đã gom được nhiều Gateway Account vào các pool và cấu hình Pool Model cho từng model. Nhưng chỉ có voice, job, wiki chat và memory bên trong server dùng được chúng. Admin muốn dùng chính các pool đó từ OpenAI SDK, Cursor, LangChain hay một script `curl`. Hiện không có endpoint công khai, không có credential cho máy, không có tên model ổn định để client gửi, và không biết ai đã dùng bao nhiêu token.

## Solution

Server có thêm **Inference API** dưới `/v1`, nói wire format OpenAI: Chat Completions, Responses dạng stateless, và Models. Admin bật nó trong config, vào trang **Inference API** trên Admin Web để tạo Inference API Key, đặt alias cho model và xem usage theo key. Client chỉ cần đổi `base_url` về server và dùng key vừa tạo.

## Mục tiêu

- `POST /v1/chat/completions`, `POST /v1/responses`, `GET /v1/models`, `GET /v1/models/{id}`, chạy được với OpenAI SDK chính thức (Python, Node) ở cả stream và không stream, có tool calls.
- Admin API `/api/admin/inference-api/*` cho trạng thái, key, alias và usage.
- Admin Web: một mục trong sidebar và ba trang (Tổng quan, Keys, Usage), thiết kế cùng ngôn ngữ với các trang LLM Gateway.

## Không thuộc mục tiêu

- Failover giữa các pool, alias trỏ nhiều Pool Model.
- Phạm vi quyền theo key, rate limit hay hạn mức token theo key.
- Responses có trạng thái (`store`, `previous_response_id`), `/v1/embeddings`, `/v1/audio/*`, `/v1/images/*`, `/v1/completions` cũ, files, batches, assistants.
- Ảnh trong message (`image_url`, `input_image`): trả 400 `unsupported_content`.
- Lộ binding `account:<key>` ra API.
- Đổi wire adapter, quota, cooldown hay `MAX_POOL_FAILOVER_ATTEMPTS` của gateway.

## Invariant phải giữ

Mỗi invariant có ít nhất một test tên theo mã (ví dụ `c2_usage_recorded_once_on_client_disconnect`).

- **C1** Lease runtime của provider được giữ tới khi stream kết thúc. Client ngắt kết nối thì stream upstream bị drop và lease được trả.
- **C2** Mỗi request `/v1` đã qua auth và resolve ghi usage theo key **đúng một lần**: thành công, lỗi, hay client ngắt giữa chừng.
- **C3** Lỗi trước byte đầu tiên gửi cho client: HTTP status cùng JSON lỗi OpenAI. Sau byte đầu tiên: báo lỗi trong stream, không đổi status (khớp Committed Attempt, G3 của gateway).
- **C4** Key bị tắt hoặc thu hồi bị từ chối (`401 invalid_api_key`) từ request kế tiếp sau khi Admin API trả thành công.
- **C5** `/v1/models` và `resolve` không bao giờ trả Pool Model đã xoá, đã tắt, mất tag `chat` hay đổi sang binding `account:`, kể cả khi thay đổi đi qua trang Providers chung.
- **C6** Override theo request luôn bị kẹp theo giới hạn của Pool Model (`valid_generation_bounds`, `context_limit_tokens`); không override thì hành vi y như hiện tại.
- **C7** Secret của key chỉ xuất hiện trong body của đúng response tạo key; không có trong log, audit, `Debug`, body lỗi hay các lần đọc sau.

## Quyết định đã chốt

- **Tên:** Inference API. Code, bảng, config `inference_api`; URL admin `/api/admin/inference-api`; route web `/inference-api`; nhãn UI "Inference API". Tên OpenAI chỉ ở translator `openai_chat`, `openai_responses`.
- **API Model Id:** `<vendor>/<model>` với `vendor = GatewayVendor::as_str()`. Thứ tự resolve: alias khớp chính xác → `vendor/model` khớp chính xác → tên trần khớp đúng một model. Khớp nhiều thì `400 ambiguous_model`, `message` liệt kê id; không khớp thì `404 model_not_found`.
- **Model lộ ra:** Pool Model `enabled`, binding `pool:<vendor>`, có tag `chat`.
- **Alias:** `[a-z0-9][a-z0-9._-]{0,63}`, không chứa `/`, không được trùng một API Model Id đang có. Một Pool Model có tối đa một alias.
- **Key:** `vela-sk-` + 32 byte ngẫu nhiên base64url (không padding). Lưu `key_hash` là SHA-256 hex và `key_prefix` là 12 ký tự đầu. Toàn quyền. Tên key 1–64 ký tự, không ký tự điều khiển.
- **Mount:** `/v1` trên cùng listener, chỉ khi `api.enabled` và `api.inference_api_enabled` cùng bật. `inference_api_enabled` mặc định `false`. Không CORS. Body tối đa 4 MiB.
- **Admin API** luôn có khi `api.enabled`, kể cả khi `/v1` tắt, để Admin chuẩn bị key và alias trước.

## Implementation Decisions

### Dữ liệu (migration `0146_inference_api.sql`, forward-only)

| Bảng | Cột chính |
|---|---|
| `inference_api_keys` | `id` PK, `name`, `key_prefix`, `key_hash` UNIQUE, `enabled`, `revision`, `created_at`, `updated_at`, `last_used_at` NULL, `revoked_at` NULL |
| `inference_api_aliases` | `alias` PK, `provider_id` UNIQUE FK `providers(id)` ON DELETE CASCADE, `created_at` |
| `inference_api_usage_hourly` | PK `(api_key_id, model_id, hour_start)`, `requests`, `failures`, `unknown_usage`, `input_tokens`, `output_tokens`, `cached_input_tokens`, `reasoning_tokens` |

- Key bị thu hồi giữ row (`revoked_at` khác NULL, `enabled = 0`) để usage cũ vẫn có tên. Danh sách key mặc định ẩn key đã thu hồi; `?include_revoked=true` thì hiện.
- Database Backup Bundle **không** mang ba bảng này: key là credential của deployment, giống Admin Password. Database Snapshot chứa hash là chấp nhận được (hash của key entropy cao).

### Refactor hỗ trợ

- `services::provider::desired_provider_by_key(db, key)` tách từ `request_snapshot` (`services/provider/diagnostic/mod.rs:101-166`). Diagnostics gọi hàm mới, hành vi giữ nguyên.
- `LlmUsageLedger` generic theo khoá bucket và sink flush. Ledger theo provider và ledger theo key dùng chung code batch, flush và shutdown.
- `LlmRequest.generation: Option<GenerationOverrides>` với `max_tokens: Option<u32>`, `temperature_percent: Option<u16>`, `reasoning_effort: Option<String>`. Gộp và kẹp **một lần** trong `GatewayHttpProvider` và `ConfiguredOpenAiLlm`; wire adapter không đổi. Thêm `UsageSource::InferenceApi` (`inference_api`).

### Deep module `services::inference_api`

```rust
pub struct InferenceApi { /* db, runtime manager, ledgers, caches */ }
impl InferenceApi {
    pub async fn authenticate(&self, bearer: &str) -> Result<Caller, InferenceError>;
    pub async fn models(&self) -> Result<Vec<ApiModel>, InferenceError>;
    pub async fn resolve(&self, model_id: &str) -> Result<ApiModel, InferenceError>;
    pub async fn run(&self, caller: &Caller, model: &ApiModel, req: LlmRequest)
        -> Result<InferenceStream, InferenceError>;
    pub async fn invalidate_keys(&self);
}
```

- `InferenceApi` nằm trong `AppState`, dựng một lần lúc wire services.
- `authenticate`: so SHA-256 của bearer với cache hash trong RAM, nạp lười ở lần dùng đầu và sau mỗi `invalidate_keys()`; trả `Caller { key_id }`. `last_used_at` ghi nền, tối đa một lần mỗi 60 giây mỗi key.
- `models`/`resolve`: snapshot catalog có version (ADR 0160, mục 10). Version là hash của các row provider LLM và alias, nên cả sửa bằng SQL thô cũng làm catalog reload (C5). Có version mới thì reload trước khi trả.
- `run`: `desired_provider_by_key` → `provider_runtime_manager.acquire_until(snapshot, deadline)` → `lease.runtimes().llm(key).provider()` → `provider.stream(req)` với `usage_source = InferenceApi`. Không đi qua limiter diagnostics.
- `InferenceStream`: `Stream<Item = Result<LlmEvent, LlmError>>`, sở hữu lease holder (C1), gom `Usage` và kết quả, ghi ledger theo key trong `Drop` hoặc khi gặp `Finished`/lỗi, chỉ một lần (C2).
- `InferenceError`: `InvalidApiKey`, `ModelNotFound`, `AmbiguousModel(Vec<String>)`, `Unavailable`, `RateLimited { retry_after_secs }`, `Upstream(LlmError)`, `Internal`.

### Translator thuần `app::inference_api::translate`

Không I/O, không async.

```rust
pub fn decode(body: &serde_json::Value) -> Result<Decoded, InferenceError>; // model_id, LlmRequest, Options
pub struct Encoder { .. }
impl Encoder {
    pub fn new(meta: ResponseMeta, opts: &Options) -> Self;   // id, created, model_id
    pub fn push(&mut self, ev: LlmEvent) -> Vec<Frame>;
    pub fn fail(&mut self, err: &InferenceError) -> Vec<Frame>;
    pub fn finish(&mut self) -> Vec<Frame>;
    pub fn into_object(self) -> serde_json::Value;             // body không stream
}
```

**`openai_chat`**

- Request:
  - `messages`: `system` và `developer` → `System`; `user` → `User`; `assistant` có `content` → `AssistantText`; `assistant` có `tool_calls` → `AssistantToolCalls` (có cả `content` thì tách thành hai message theo thứ tự text rồi calls); `tool` → `ToolResult`.
  - `content` dạng mảng: nối các phần `text` bằng `\n`; gặp phần khác thì `400 unsupported_content`.
  - `tools[].function` → `ToolDefinition` (thiếu `parameters` thì dùng `{"type":"object","properties":{}}`). `tool_choice` chỉ nhận `auto`/`none`/không gửi; `none` thì bỏ tools. `/v1/responses` áp dụng cùng luật.
  - `max_completion_tokens` (ưu tiên) hoặc `max_tokens`, `temperature` (0–2 → percent), `reasoning_effort` → `GenerationOverrides`.
  - `stream`, `stream_options.include_usage` → `Options`. `n > 1` thì 400 `unsupported_parameter`. Bỏ qua `user`, `metadata`, `seed`, `top_p`, `presence_penalty`, `frequency_penalty`, `logit_bias`, `parallel_tool_calls`.
- Stream: `chat.completion.chunk` với `id = chatcmpl-<uuid>`.
  - Chunk đầu có `delta.role = "assistant"`.
  - `TextDelta` → `delta.content`.
  - `ToolCall` → một chunk `delta.tool_calls[{index, id, type:"function", function:{name, arguments}}]`.
  - `Usage` → giữ lại; khi `include_usage` thì phát chunk `choices: []` kèm `usage` sau chunk `finish_reason`.
  - `Finished` → `finish_reason` là `tool_calls` nếu đã có tool call, ngược lại `stop`; rồi `data: [DONE]`.
  - `Activity` bỏ qua (keep-alive SSE lo giữ kết nối).
- Không stream: `chat.completion` với `message.content` (null khi chỉ có tool call), `message.tool_calls`, `finish_reason`, `usage` (thiếu thì bỏ field, không ghi 0).

**`openai_responses`** (stateless)

- Request:
  - `input` là string → một `User`.
  - `input` là mảng item: `{type:"message", role, content}` với content là string hoặc mảng `input_text`/`output_text` (`system`/`developer` → `System`, `user` → `User`, `assistant` → `AssistantText`); `{type:"function_call", call_id, name, arguments}` (gộp các call liền nhau thành một `AssistantToolCalls`); `{type:"function_call_output", call_id, output}` → `ToolResult`.
  - `instructions` → `System` đứng đầu.
  - `tools[]` chỉ nhận `{type:"function", name, description, parameters}`; tool built-in (`web_search`, `file_search`, ...) thì 400 `unsupported_tool`.
  - `max_output_tokens`, `temperature`, `reasoning.effort` → override.
  - `previous_response_id` có giá trị hoặc `store: true` → 400 `unsupported_parameter`. Không gửi `store` thì coi là `false`.
  - Tham chiếu chiều ngược: `build_responses_body`, `parse_usage`, `normalize_tool_parameters` trong `providers/llm/gateway/wire_codex.rs`.
- Stream SSE, mỗi frame có `event:` và `data:` mang `type` và `sequence_number` tăng dần:
  1. `response.created` và `response.in_progress` (object `response` với `status: "in_progress"`).
  2. Text: `response.output_item.added` (message), `response.content_part.added`, các `response.output_text.delta`, rồi `response.output_text.done`, `response.content_part.done`, `response.output_item.done`.
  3. Mỗi `ToolCall`: `response.output_item.added` (function_call), `response.function_call_arguments.delta` (toàn bộ arguments), `response.function_call_arguments.done`, `response.output_item.done`.
  4. `response.completed` với `output[]` đầy đủ và `usage` (`input_tokens`, `output_tokens`, `input_tokens_details.cached_tokens`, `output_tokens_details.reasoning_tokens`).
  - Lỗi sau byte đầu: `response.failed` với `response.error {code, message}`.
- Không stream: object `response` như trong `response.completed`.

### Lớp HTTP `app::inference_api`

- Router nest `/v1` trong `src/app/mod.rs` cạnh nest admin, chỉ khi cờ bật. Layer: request_id (dùng lại middleware admin), `DefaultBodyLimit::max(4 MiB)`, auth.
- Auth: đúng một header `Authorization: Bearer <key>`; thiếu, nhiều header hay sai đều `401 invalid_api_key`. Đặt `Caller` vào extension.
- Lỗi:

| Lỗi | Status | `type` | `code` |
|---|---|---|---|
| Thiếu/sai key | 401 | `authentication_error` | `invalid_api_key` |
| Body không phải JSON, thiếu field, field sai kiểu | 400 | `invalid_request_error` | `invalid_request` (`param` là field) |
| Tham số/nội dung/tool không hỗ trợ | 400 | `invalid_request_error` | `unsupported_parameter` / `unsupported_content` / `unsupported_tool` |
| Model mơ hồ | 400 | `invalid_request_error` | `ambiguous_model` |
| Model không có | 404 | `invalid_request_error` | `model_not_found` |
| Body quá lớn | 413 | `invalid_request_error` | `request_too_large` |
| Pool bận, hết lease (`RuntimeError::Busy`)/rate limit | 429 | `rate_limit_error` | `rate_limited` (+ `Retry-After` nếu biết) |
| Lỗi runtime khác (timeout, thiếu bộ nhớ, chưa sẵn sàng), `LlmError::Rejected`, `LlmError::UnsupportedCapability` | 503 | `server_error` | `model_unavailable` |
| Lỗi upstream khác | 502 | `server_error` | `upstream_error` |
| Còn lại | 500 | `server_error` | `internal_error` |

- Header `x-request-id` có ở mọi response. `message` không chứa text thô của upstream, đường dẫn hay secret.
- SSE: `content-type: text/event-stream`, `cache-control: no-cache`, keep-alive comment mỗi 15 giây.
- `GET /v1/models`: `{object:"list", data:[{id, object:"model", created, owned_by}]}`. Mỗi Pool Model ra một entry theo API Model Id, và thêm một entry theo alias nếu có. `created` là `created_at` của Pool Model; `owned_by` là vendor.
- `GET /v1/models/{*id}`: một entry; `404 model_not_found` nếu không có.

### Admin API `app::admin::inference_api`

Theo khuôn của `app::admin::llm_gateway`: `json()`, `error()`, `If-Match` cho PATCH, lỗi `{"error":{"code","request_id"}}`, audit trong cùng transaction.

| Method | Path dưới `/api/admin/inference-api` | Body / query | Trả |
|---|---|---|---|
| GET | `/status` | | `{status:{enabled, base_path:"/v1", key_count, model_count}}` |
| GET | `/keys` | `?include_revoked=` | `{keys:[Key]}` |
| POST | `/keys` | `{name}` | 201 `{key: Key, secret}` |
| PATCH | `/keys/{id}` | `{name?, enabled?}`, `If-Match` | `{key: Key}`; key đã thu hồi thì 409 `key_revoked` |
| DELETE | `/keys/{id}` | | 204; thu hồi lần hai vẫn 204 |
| GET | `/models` | | `{models:[ApiModelView]}` |
| PUT | `/models/{provider_key}/alias` | `{alias}` | `{model: ApiModelView}`; 409 `alias_conflict`; 422 `invalid_alias`; 404 `model_not_found` nếu Pool Model không lộ ra |
| DELETE | `/models/{provider_key}/alias` | | 204 |
| GET | `/usage` | `range=24h\|7d\|30d`, `bucket=hour\|day`, `key_id?` | `{usage:{range, bucket, totals, series, by_key, by_model}}` |

- `Key = {id, name, key_prefix, enabled, revision, created_at, updated_at, last_used_at, revoked_at}`.
- `ApiModelView = {model_id, alias, vendor, model, provider_key, display_name, enabled, tags}`.
- Counts trong usage = `{requests, failures, unknown_usage, input_tokens, output_tokens, cached_input_tokens, reasoning_tokens}`, giống `llm-usage` hiện có.
- Mutation key gọi `invalidate_keys()` sau commit. Audit resource `inference_api_key` (create, update, revoke) và `inference_api_alias` (set, delete); không có trường nào chứa secret hay hash.

### Admin Web

**Ngôn ngữ thiết kế:** dùng đúng hệ thống đang có của Studio, không thêm thư viện UI hay chart.

- Khung trang: `DirectoryHero` với tone mới `inference` (thêm vào union `tone` và CSS của hero, phối màu cyan/mint để khác tím của `gateway`), các panel `studio-panel`, lưới hai cột `lg:grid-cols-[minmax(0,1fr)_315px]` như `LlmGatewayPage.vue`.
- Loading: skeleton `card-shimmer` đúng hình khối của nội dung thật, không dùng spinner toàn trang.
- Empty state: icon Lucide trong ô tròn mềm, một câu giải thích, một nút hành động chính.
- Định danh kỹ thuật (API Model Id, key prefix, base URL) dùng font mono, có nút copy nhỏ với phản hồi "Đã copy" 1,5 giây.
- Vendor hiển thị bằng chip logo từ `vendorMeta()` trong `pages/gateway/llmGatewayUi.ts`.
- Thao tác theo dòng gom vào `ActionMenu` (`components/ui/action-menu`); thao tác phá huỷ (thu hồi key, xoá alias) dùng `ConfirmDialog` tone destructive, nói rõ hậu quả.
- Thành công thì toast ngắn; lỗi dùng `formatApiError` + `useErrorToast()`.
- Responsive: dưới `md`, bảng chuyển thành danh sách thẻ; không cuộn ngang toàn trang.
- Truy cập: mọi nút icon có `aria-label`, `focus-visible` rõ, modal giữ focus, thứ tự tab hợp lý.
- Mọi chuỗi có en và vi trong `src/i18n/inference-api.ts`.

**Điều hướng:** item "Inference API" (icon `KeyRound`) trong nhóm Infrastructure, ngay sau LLM Gateway. Ba route: `/inference-api` (Tổng quan), `/inference-api/keys`, `/inference-api/usage`. Ba trang có thanh tab con chung (Tổng quan · Keys · Usage) ngay dưới hero, dùng `router-link`, active theo route.

**Trang Tổng quan**

- Hero: eyebrow "Infrastructure", tiêu đề "Inference API", intro một câu. Stats: Trạng thái (Bật/Tắt), số key đang hoạt động, số model lộ ra, request 24h. Actions: "Tạo key" (primary, mở modal tạo key rồi chuyển sang trang Keys), "Làm mới" (ghost).
- API tắt: banner amber trên cùng, nói Inference API đang tắt, kèm đoạn config `api.inference_api_enabled = true` có nút copy và ghi chú cần khởi động lại server. Các phần khác vẫn dùng được.
- Cột trái, panel "Models": bảng gồm vendor chip, API Model Id (mono + copy), alias (chip, hoặc nút "Đặt alias"), display name, tags. Sửa alias inline: ô input mono với validate tức thì theo regex, Enter để lưu, Esc để huỷ, lỗi 409/422 hiện ngay dưới ô. Xoá alias qua `ActionMenu` → `ConfirmDialog`. Link "Mở Pool Model" sang trang editor của gateway. Không có model nào: empty state dẫn sang trang LLM Gateway để thêm Pool Model.
- Cột phải:
  - Panel "Kết nối": Base URL (`origin + base_path`, mono + copy).
  - Panel "Quickstart": tab `curl` · `Python` · `Node` (dùng `components/ui/tabs`), code block mono nền tối hơn panel, nút copy góc phải. Snippet điền sẵn base URL và model đầu tiên; key hiện là `$INFERENCE_API_KEY`.
  - Ghi chú ngắn: tương thích OpenAI SDK qua `base_url`.

**Trang Keys**

- Bảng: tên, prefix `vela-sk-AbCd…` (mono), trạng thái (badge Hoạt động / Tắt / Đã thu hồi), lần dùng cuối (thời gian tương đối, tooltip giờ đầy đủ; "Chưa dùng" khi null), ngày tạo, `ActionMenu` (Đổi tên, Bật/Tắt, Thu hồi). Toggle "Hiện key đã thu hồi" ở thanh công cụ, cạnh ô tìm theo tên.
- Tạo key: `BaseModal` một ô tên (autofocus, đếm ký tự, validate 1–64). Thành công thì đóng modal và mở `SecretRevealModal`.
- `SecretRevealModal` (`components/admin/SecretRevealModal.vue`, dùng lại được):
  - Callout amber "Key chỉ hiện một lần. Hãy lưu ngay vào nơi an toàn."
  - Secret trong ô mono chỉ đọc, chọn toàn bộ khi click, nút Copy lớn đổi thành "Đã copy" khi xong.
  - Checkbox "Tôi đã lưu key này"; nút "Xong" chỉ bật khi đã tick. Esc, click nền và nút đóng bị chặn cho tới khi tick.
  - Khi đóng, secret bị xoá khỏi state của component.
- Đổi tên: modal nhỏ, gửi `If-Match`; 409 thì báo dữ liệu đã đổi và tải lại.
- Thu hồi: `ConfirmDialog` destructive, nêu tên key và việc mọi client đang dùng key sẽ bị từ chối ngay. Không hoàn tác được.
- Không có key nào: empty state "Chưa có Inference API Key" với nút "Tạo key".

**Trang Usage**

- Thanh công cụ: segmented control `24h · 7 ngày · 30 ngày` (bucket tự chọn: 24h → hour, còn lại → day), select lọc theo key (Tất cả + từng key, gồm key đã thu hồi có hậu tố "(đã thu hồi)").
- Hàng KPI 4 thẻ: Requests, Tỉ lệ lỗi, Input tokens, Output tokens (số rút gọn `12.4K`, tooltip số đầy đủ).
- Biểu đồ cột chồng input/output tokens theo bucket, tách logic SVG từ `components/providers/ProviderUsagePanel.vue` thành component chung `UsageBarChart.vue` nếu tách gọn; tooltip khi hover theo cột, trục thời gian theo locale.
- Hai bảng breakdown "Theo key" và "Theo model": tên, requests, tokens, thanh tỉ lệ ngang theo tổng tokens. Click một key trong bảng thì đặt bộ lọc key.
- Không có dữ liệu: empty state "Chưa có lượt gọi nào trong khoảng này".

### Tài liệu

- `docs/api/inference-api.md`: cách bật, tạo key, model id/alias, ví dụ `curl` + OpenAI SDK (Python, Node), bảng lỗi, giới hạn của bản này.
- `config.example.toml`: `api.inference_api_enabled = false` kèm comment.
- Postman collection `docs/api/00-all-apis.postman_collection.json`: thêm nhóm Inference API và Admin Inference API.

## Testing Decisions

Test kiểm hành vi nhìn từ ngoài qua đúng interface; không test hàm hash hay cấu trúc bảng trực tiếp. Mọi test chạy qua `scripts/agent-test.sh`.

### Seam 1: translator thuần (`decode`, `Encoder`)

Unit test trên JSON vào/ra, không HTTP.

- Mỗi role và mỗi dạng content của hai format map đúng sang `ChatMessage`; tham số không hỗ trợ trả đúng mã lỗi và `param`.
- Thứ tự frame Responses đúng tuyệt đối cho: chỉ text, chỉ tool call, text rồi tool call, lỗi sau byte đầu. `sequence_number` tăng liên tục.
- Chat: `finish_reason` đúng, chunk usage chỉ khi `include_usage`, `[DONE]` luôn cuối.
- Stream và không stream (`into_object`) cho cùng nội dung với cùng chuỗi `LlmEvent`.

### Seam 2: `InferenceApi` với fake `LlmProvider`

- Resolve: alias, `vendor/model`, tên trần duy nhất, tên trần mơ hồ, không có (C5 kèm: tắt Pool Model qua `UPDATE providers` trực tiếp rồi resolve lại).
- `authenticate`: key đúng, key sai, key tắt, key thu hồi sau `invalidate_keys()` (C4).
- `InferenceStream`: drop giữa stream thì lease được trả và usage ghi một lần (C1, C2); lỗi upstream vẫn ghi một lần với `failures = 1`.

### Seam 3: HTTP thật

Harness theo `src/app/admin/llm_gateway/tests.rs`: SQLite tạm, `router_with_state` trên `127.0.0.1:0`, fake gateway hub và fake provider, gọi bằng `reqwest`.

- `/v1` không mount khi cờ tắt (404), có khi bật.
- 401 cho thiếu key, sai key, nhiều header.
- `/v1/models` và `/v1/models/{vendor/model}` (id có `/`).
- Chat SSE và không stream, có tool call round-trip; Responses SSE và không stream.
- C3: provider lỗi trước byte đầu → status HTTP; lỗi sau byte đầu → frame lỗi trong stream với status 200.
- Admin API: CRUD key (secret chỉ có ở POST — C7), PATCH sai revision 409, alias conflict 409, usage sau vài request phản ánh đúng key và model.

### Seam 4: Admin Web

Vitest + `@vue/test-utils` cho API client và từng trang (mẫu `pages/gateway/LlmGatewayPage.test.ts`): render theo dữ liệu, empty state, banner khi tắt, sửa alias inline (validate, 409), `SecretRevealModal` không đóng được trước khi tick, thu hồi qua confirm. Playwright: điều hướng sidebar tới ba trang.

### Gate

- Rust: test hẹp `targeted inference_api vela-server`, `targeted provider::diagnostic vela-server`, `targeted llm_usage vela-server`, `targeted llm_gateway vela-server`, `targeted providers::llm::gateway vela-server`; rồi `package vela-server`; `full` trước khi resolve ticket cuối.
- Web: `web test`, `web typecheck`, `web build`; `web e2e` ở ticket cuối.

## Tickets

| # | Ticket | Blocked by | Status |
|---|---|---|---|
| 01 | [Snapshot provider dùng chung](issues/01-snapshot-provider-dung-chung.md) | — | ready-for-agent |
| 02 | [Ledger usage generic](issues/02-ledger-usage-generic.md) | — | ready-for-agent |
| 03 | [GenerationOverrides trong LlmRequest](issues/03-generation-overrides.md) | — | ready-for-agent |
| 04 | [Inference API Key, router /v1 và danh sách model](issues/04-key-router-va-models.md) | — | ready-for-agent |
| 05 | [API Model Alias và resolve model](issues/05-alias-va-resolve.md) | 04 | ready-for-agent |
| 06 | [Chat Completions qua InferenceStream](issues/06-chat-completions.md) | 01, 02, 03, 05 | ready-for-agent |
| 07 | [Responses stateless](issues/07-responses.md) | 06 | ready-for-agent |
| 08 | [Admin API trạng thái và usage](issues/08-admin-status-va-usage.md) | 06 | ready-for-agent |
| 09 | [Admin Web: điều hướng và trang Tổng quan](issues/09-web-tong-quan.md) | — (contract ở spec) | ready-for-agent |
| 10 | [Admin Web: trang Keys và SecretRevealModal](issues/10-web-keys.md) | 09 | ready-for-agent |
| 11 | [Admin Web: trang Usage](issues/11-web-usage.md) | 09 | ready-for-agent |
| 12 | [Tài liệu, e2e và kiểm tra toàn luồng](issues/12-tai-lieu-va-kiem-tra.md) | 07, 08, 10, 11 | ready-for-agent |

Thứ tự: 01, 02, 03, 04 chạy song song được (sửa file khác nhau). 05 sau 04. 06 cần cả 01–05. 07 và 08 song song sau 06. Nhánh web 09 → 10, 11 chạy song song với toàn bộ backend vì dựa trên contract trong spec; kiểm tra với server thật ở 12.
