# Gom LLM Gateway vào crate `llm-gateway`, một provider duy nhất ở vela-server

Status: ready-for-agent

Liên quan: [docs/vela-server-build-split-assessment.md](../../docs/vela-server-build-split-assessment.md) mục 7. Spec này thay cho bước 4 ("Tách crate `llm-gateway`") của lộ trình ở mục 6 và mở rộng phạm vi của nó. Cần một ADR mới (đánh số kế tiếp sau 0168) ghi lại quyết định; xem [Tài liệu cần sửa](#tài-liệu-cần-sửa).

## Problem Statement

Logic gateway đang nằm ở hai nơi trong `vela-server`:

- `services/llm_gateway`: tài khoản, OAuth, refresh, quota, lease, driver theo vendor.
- `providers/llm/gateway`: wire (`wire_anthropic`, `wire_codex`, `wire_gemini`, `wire_openai`), `GatewayHttpProvider`, `LateBoundGatewayProvider`, Muse.

Mỗi model dùng qua gateway là một dòng trong bảng `providers`: adapter `llm_gateway`, `gateway_binding` có dạng `pool:<vendor>` hoặc `account:<key>`, kèm `model`, tags, timeout và giới hạn token. Ngoài ra, một dòng `openai` cũng có thể mượn gateway qua `gateway_binding`. File config cũng khai báo được các instance như vậy (`[providers.llm.instances.<key>]` với adapter `llm_gateway`, hoặc `openai` có `gateway_binding`), với provider ref là `config:llm:<key>`. Agent, template, news, knowledge và background chọn LLM theo key của dòng đó.

Hệ quả:

- Thêm một model là thêm một provider. Muốn đổi vendor thì phải đổi provider của agent.
- Định tuyến theo vendor nằm rải rác: `delegates_credentials_to_gateway`, `ResolvedLlmProvider::gateway_binding`, `task_flow/model_gateway/route.rs`, `pool_models`, `inference_api/catalog.rs`.
- Sửa wire thì phải biên dịch lại cả `vela-server`. Gateway không tách được thành crate vì wire phụ thuộc vào `providers::llm`.

## Solution

1. Toàn bộ logic gateway nằm trong crate `crates/llm-gateway`, gồm: tài khoản, OAuth, lease, driver, wire HTTP, danh mục model và cách phân tích model ref. Riêng Muse ở lại `vela-server` trong đợt này.
2. `vela-server` có **một** LLM provider cho gateway. Muốn chọn vendor hay pool thì ghi vào model ref: `cx/gpt-6-luna`, `gm/gemini-3-pro`.
3. Cấu hình theo model (tags, context, max_tokens, timeout…) chuyển từ bảng `providers` sang bảng `llm_gateway_models` do crate quản lý.

## Mục tiêu

- `services/llm_gateway` và `providers/llm/gateway` (trừ Muse) không còn trong `vela-server`.
- Không còn adapter `llm_gateway` trong registry provider. Không dòng nào trong bảng `providers` mang `gateway_binding`.
- Agent và các nơi chọn LLM khác lưu được `gateway:cx/gpt-6-luna` và gọi được model đó.
- Inference API nhận `cx/gpt-6-luna`. Các id dài cũ (`openai_codex/gpt-6-luna`) và alias vẫn chạy.
- Dữ liệu hiện có chuyển tự động bằng migration, gồm cả ref `config:llm:<key>` trỏ tới instance gateway trong file config. Không agent nào mất LLM sau khi nâng cấp.
- Backup chứa `llm_gateway_models`. Nhập một backup cũ vẫn ra dữ liệu theo mô hình mới.
- Sửa wire hoặc lease chỉ biên dịch lại `llm-gateway` và các crate phía trên.

## Không thuộc mục tiêu

- Chuyển Muse (`noise`, `proto`, `pool`, `workflow`, `MuseProvider`, `muse_task`, `muse_ops`) vào crate. Muse làm ở đợt sau, khi các trait `AgentTaskProvider` và `DurableMediaProvider` đã xuống crate.
- Chuyển trait `LlmProvider`, `AgentTaskProvider`, `DurableMediaProvider`, `OperationJournal` ra khỏi `vela-server`.
- Đổi thuật toán chọn tài khoản, failover, cooldown hay refresh. Việc này chỉ di chuyển code và đổi cách đặt tên.
- Thêm vendor mới.
- Tách `providers` thành crate (bước 5 của lộ trình).

## Invariant phải giữ

Mỗi invariant có ít nhất một test tên theo mã, ví dụ `g2_model_ref_round_trip`. Riêng G1 được phủ bằng các test wire chuyển nguyên, giữ tên cũ, cộng thêm test `g1_*` mới cho đường đi qua facade.

- **G1** Hành vi gọi model không đổi. Cùng một model, cùng một vendor và tài khoản, thì request gửi lên upstream (header, body, endpoint) giống hệt trước khi đổi. Các test wire hiện có trong `providers/llm/gateway/tests.rs` phải chuyển sang crate và pass mà không sửa phần so sánh.
- **G2** Model ref có một dạng chuẩn duy nhất. Sau `parse` rồi `to_string` thì luôn ra dạng mã ngắn. Mã ngắn, tên vendor dài và chữ hoa hay chữ thường ở phần vendor đều parse ra cùng một giá trị. Phần tên model giữ nguyên, không đổi hoa thường.
- **G3** Crate `llm-gateway` không phụ thuộc `vela-server`. Nó chỉ phụ thuộc `llm-types`, `secrets`, `browser` và các crate ngoài.
- **G4** Migration dữ liệu chạy được nhiều lần. Chạy lại trên dữ liệu đã chuyển không đổi gì. Một dòng không chuyển được thì giữ nguyên và log, không làm hỏng các dòng còn lại.
- **G5** Model ref trỏ tới model chưa có trong `llm_gateway_models`, hoặc model đang tắt, thì không gọi upstream. Lời gọi trả `LlmError::Rejected` và log `warn` kèm model ref.
- **G6** Mỗi provider ref chỉ có một nguồn cấu hình. Ref `gateway:*` chỉ đọc `llm_gateway_models`, không bao giờ đọc bảng `providers` hay file config. Ref cũ (key của dòng `providers`, `config:llm:<key>`) vẫn đọc nguồn cũ cho tới khi issue 08 đổi ref và issue 09 gỡ adapter.

## Quyết định đã chốt

### Model ref

```
<vendor>/<model>[@<account_key>]
```

| Mã | Vendor (`GatewayVendor`) | Tên dài chấp nhận khi parse |
| --- | --- | --- |
| `cc` | `Anthropic` | `anthropic` |
| `cx` | `OpenaiCodex` | `openai_codex` |
| `gm` | `Gemini` | `gemini` |
| `gh` | `GithubCopilot` | `github_copilot` |
| `mu` | `Muse` | `muse` |

- Không có `@`: gọi qua pool của vendor, tương đương `pool:<vendor>` hiện nay.
- Có `@<account_key>`: ghim một tài khoản, tương đương `account:<key>`. Vendor của tài khoản phải trùng vendor trong ref. Nếu khác thì trả `Rejected` (G5).
- `<model>` không rỗng, tối đa 256 ký tự, không chứa `@` và khoảng trắng. Được chứa `/` (ví dụ model id có namespace). Ref chỉ tách ở dấu `/` **đầu tiên**.
- Kiểu `ModelRef { vendor, model, account: Option<String> }` có `parse`, `Display` (dạng chuẩn) và `binding() -> GatewayBinding`.

### Provider ref ở vela-server

Mọi chỗ đang lưu provider ref của LLM (agent settings, template, news, knowledge, background) vẫn lưu một chuỗi. Gateway có thêm một origin mới:

```
gateway:<model ref>        ví dụ  gateway:cx/gpt-6-luna
```

- `ProviderRef::parse` nhận origin `gateway:`. Phần sau là model ref, được kiểm bằng `ModelRef::parse`, không dùng quy tắc ký tự của key.
- Đây là provider "duy nhất": mọi ref `gateway:*` đều đi qua cùng một `GatewayLlmProvider`. Model lấy từ ref, không lấy từ config của dòng provider.
- Provider ref `pool:muse` cũ được chuyển thành `gateway:mu/<model>` bằng migration (xem issue 08).

### Danh mục model (`llm_gateway_models`, crate sở hữu)

| Cột | Kiểu | Ghi chú |
| --- | --- | --- |
| `id` | INTEGER PK | |
| `model_ref` | TEXT UNIQUE | Dạng chuẩn, không có `@account` |
| `vendor` | TEXT | `GatewayVendor::as_str()` |
| `model` | TEXT | Tên model upstream |
| `display_name` | TEXT | |
| `enabled` | INTEGER | |
| `tags_json` | TEXT | Như `tags` hiện có trong config provider |
| `context_limit_tokens` | INTEGER NULL | |
| `max_tokens` | INTEGER NULL | |
| `reasoning_effort` | TEXT NULL | |
| `temperature_percent` | INTEGER NULL | |
| `timeout_profile` | TEXT NULL | |
| `first_byte_ms`, `idle_ms`, `max_total_ms` | INTEGER NULL | |
| `options_json` | TEXT NULL | Tùy chọn riêng của vendor. Hiện chỉ Muse dùng: `account_concurrency` |
| `created_at`, `updated_at` | INTEGER | |

- Một model ref có `@account` dùng cấu hình của dòng không có `@`.
- `tags_json` luôn có giá trị sau migration. Dòng Muse không có `tags` thì ghi tags mặc định hiện nay (`chat`, `vision`, `image`, `video`), để không mất khả năng ảnh và video.
- `base_url` override của provider gateway bị bỏ. Nếu migration gặp dòng có `base_url` khác rỗng thì log `warn` và bỏ giá trị đó (G4). Trước khi viết migration, phải đếm số dòng như vậy trên DB dev và ghi kết quả vào Comments của issue 08.
- Migration SQL nằm ở `crates/vela-server/migrations` như các bảng khác. Crate chỉ phụ thuộc schema, giống `llm_gateway_accounts` hiện nay.

### Instance gateway trong file config

- Issue 08 xử lý instance `llm_gateway` và `openai` có `gateway_binding` trong file config như dòng `providers`: tạo dòng `llm_gateway_models` nếu chưa có, đổi mọi ref `config:llm:<key>` trỏ tới instance đó sang `gateway:<model ref>`. File config không bị sửa.
- Issue 09: parse file config gặp adapter `llm_gateway` hoặc trường `gateway_binding` thì dừng khởi động, với lỗi nêu tên instance và bảo dùng model trong `llm_gateway_models` thay thế.

### Backup

- Bundle backup chứa `llm_gateway_models` (codec, inspector, importer `replace` và `upsert`), giống `llm_gateway_accounts` hiện nay.
- Sau khi nhập một backup, chạy lại migration dữ liệu của issue 08. Nhờ G4, backup mới không bị đổi gì, còn backup cũ được chuyển sang mô hình mới.

### Phân tầng sau khi xong

```
llm-types     LlmCapabilityTag, LlmRequest, LlmEvent, LlmEventStream, LlmError, LlmOutput, ToolCall…
secrets       SecretRef, SecretValue, SecretResolver, CredentialCipher, SecretString
llm-gateway   types, leases, hub, vendors (gồm credential Muse), oauth_flow,
              wire HTTP, ModelRef, GatewayModels (repo + catalog), Gateway (open_chat, vision)
vela-server   GatewayLlmProvider (impl LlmProvider, chuyển mu/* sang Muse),
              Muse, task_flow, inference_api, app/admin
```

## Implementation Decisions

### Các kiểu LLM xuống `llm-types`

Chuyển từ `providers/llm/mod.rs` sang crate `llm-types`: `LlmRequest` và các kiểu con, `LlmEvent`, `LlmEventStream`, `LlmError`, `LlmOutput`, `ToolCall`, cùng các kiểu message và generation mà chúng dùng. `providers::llm` re-export lại, nên các file đang dùng không phải sửa đường dẫn.

`LlmProvider`, `LlmOperation`, `AgentTaskProvider`, `DurableMediaProvider` ở lại `vela-server`. Nếu một kiểu cần chuyển lại kéo theo kiểu của `orchestrator` hoặc `vela-server`, thì dừng lại và ghi vào Comments của issue 01 trước khi kéo thêm.

### Crate `secrets`

Làm theo mục 7.5 bước 1 của tài liệu đánh giá. `adapter_supports_credential`, `provider_secret_env` và `provider_secret_env_for_config` ở lại `vela-server`.

### Crate `llm-gateway`

- Chuyển nguyên `services/llm_gateway/*` vào crate, cùng repo `database/llm_gateway/accounts.rs`, truy vấn `list_llm_configs` và `unix_seconds`. Làm theo mục 7.5 bước 2–5 của tài liệu, chọn cách "đơn giản" cho `load_bound_providers`.
- `load_bound_providers` sau khi chuyển liệt kê các provider ref `gateway:*@<account>` còn được tham chiếu. Crate không biết các bảng của `vela-server` (G3), nên nguồn này do `vela-server` cung cấp qua một trait nhỏ của crate, truyền vào khi dựng hub. Phần này làm ở issue 08, dùng danh sách chỗ lưu ref mà issue 08 lập ra. Trước đó vẫn đọc bảng `providers` như cũ.
- Feature `test-support` mở `FakeOAuthVendorDriver`, `GatewayRecords` và `GatewayLeases::replace_records` cho test của `vela-server`, giống crate `browser`.
- Trong giai đoạn chuyển tiếp, `vela-server` giữ `pub use llm_gateway as ...` tại `services::llm_gateway`. Issue 09 gỡ bỏ phần này.

### Wire và `Gateway`

- Chuyển `wire/`, `wire_anthropic.rs`, `wire_codex.rs`, `wire_gemini.rs`, `wire_openai.rs` và phần HTTP của `provider/` (`chat.rs`, `vision.rs`, `wire.rs`, trừ Muse) vào `llm_gateway::wire`.
- Crate có một facade:

  ```rust
  impl Gateway {
      pub async fn open_chat(&self, model: &ModelRef, request: &LlmRequest, opts: &CallOptions)
          -> Result<GatewayCallStream, GatewayCallError>;
      pub async fn vision(&self, model: &ModelRef, prompt: &str, image: &[u8], mime: &str, opts: &CallOptions)
          -> Result<LlmOutput, GatewayCallError>;
  }
  ```

  `CallOptions` gộp các tham số theo model (max_tokens, reasoning_effort, temperature, giới hạn thời gian, `strict_completion`), lấy từ `llm_gateway_models` và cho phép request ghi đè, như `route.rs` đang làm.
- `Gateway` trả `GatewayCallError`. Việc chuyển sang `LlmError` dùng `impl From<GatewayCallError> for LlmError`, chuyển xuống crate cùng `LlmError` (G3 vẫn giữ, vì `LlmError` đã ở `llm-types`).
- `mu/*` không đi qua `Gateway::open_chat`. Facade trả `Rejected` cho `Muse`; `vela-server` chuyển sang Muse trước khi gọi.

### `GatewayLlmProvider` ở vela-server

- Một kiểu duy nhất, implement `LlmProvider`, được dựng một lần cho mỗi model ref khi `providers/database_loader.rs` hoặc `task_flow` resolve ref `gateway:*`. Nó thay cho `GatewayProvider::{Http, LateBound}` và adapter `llm_gateway`.
- `vendor == Muse` thì dựng `MuseProvider` với cấu hình lấy từ `llm_gateway_models.options_json`. Các vendor khác gọi `Gateway`.
- `agent_task()` và `durable_media()` chuyển tiếp sang `MuseProvider` khi vendor là Muse, như `late_bound.rs` đang làm. Vendor khác trả `None`. Thiếu bước này thì luồng ảnh và video (`media_backend`, `muse_task`) mất Muse.
- `capability_tags` lấy từ `tags_json` của model.
- Metering (`meter_llm`) dùng provider ref `gateway:<model ref>` và `provider_id = None`.

### `task_flow`

- `ResolvedLlmProvider` bỏ trường `gateway_binding`, thêm `gateway_model: Option<ModelRef>`. Catalog provider của agent liệt kê mỗi dòng `llm_gateway_models` đang bật thành một mục `gateway:<model ref>`.
- `model_gateway/route.rs`: `Route::Gateway` dùng `Gateway::open_chat` với model ref. Fingerprint của route lấy theo model ref thay cho binding.
- `is_muse_provider` chỉ dựa vào `gateway_model.vendor == Muse`. Bỏ hết các heuristic: so chuỗi `pool:muse`, `adapter == "muse"` (không còn adapter nào tên này), tiền tố `muse` của tên model, và `muse_options.is_some()`.

### Inference API

- `ApiModel.model_id` là model ref dạng chuẩn. Khi phân tích `model` từ client, thử theo thứ tự: alias, rồi `ModelRef::parse` (nhận cả tên dài nhờ G2).
- Catalog đọc từ `llm_gateway_models`, không đọc từ `PoolModels` và bảng `providers` nữa. Hash phiên bản tính trên `llm_gateway_models` và bảng alias.
- Bảng alias `inference_api_aliases` đang trỏ tới `provider_id` với `REFERENCES providers(id) ON DELETE CASCADE`. Làm ba bước để không mất alias:
  1. Issue 07: thêm cột `model_ref TEXT NULL UNIQUE`, giữ `provider_id`. Code đọc `model_ref`.
  2. Issue 08: điền `model_ref` từ `provider_id`.
  3. Issue 09: dựng lại bảng, bỏ `provider_id` và FK, đặt `model_ref NOT NULL`, **trước** khi xoá các dòng provider cũ (cùng một migration, theo đúng thứ tự này).
- `inference_api_usage_hourly.model_id` đang lưu id dài (`openai_codex/<model>`). Issue 08 đổi sang dạng chuẩn. Dòng trùng khoá (`api_key_id`, `model_id`, `hour_start`) thì cộng dồn các bộ đếm.

### Admin

- API `app/admin/llm_gateway` thêm CRUD cho `llm_gateway_models`, định danh theo `id` trên URL (model ref có thể chứa `/`), thay cho các endpoint pool model hiện đang ghi vào bảng `providers`. Kiểu view (`GatewayPoolModelView`, `CreatePoolModelRequest`, `UpdatePoolModelPatch`) chuyển sang dựa trên dòng model.
- Admin web: `LlmGatewayModelsPage.vue` và `LlmGatewayModelEditorPage.vue` dùng API mới. `ProviderFormModal.vue` và `ProviderCreatePage.vue` không còn tạo được provider `llm_gateway`, cũng như trường `gateway_binding` cho `openai`. Ô chọn LLM của agent hiển thị các mục `gateway:*`.

## Kiểm tra

- Theo từng issue: `scripts/agent-test.sh targeted <filter> <crate>`, rồi `scripts/agent-test.sh package <crate>` cho mọi crate bị đụng.
- Cuối mỗi issue: `scripts/agent-test.sh check <crate>` cho từng crate trong workspace bị đụng (lệnh `check` chỉ nhận một crate, mặc định `vela-server`). Issue 09 chạy `scripts/agent-test.sh full`.
- Issue đụng admin web: `scripts/agent-test.sh web test` và `web typecheck`.
- Đo lại thời gian build theo mục "Cách đo lại" của tài liệu đánh giá sau issue 04 và issue 09. Ghi số vào tài liệu.

## Tài liệu cần sửa

- ADR mới: "LLM Gateway là một crate và một provider; model ref `<vendor>/<model>`". Ghi lý do chọn provider duy nhất, bảng mã vendor, provider ref `gateway:`, và lý do Muse làm sau.
- `docs/vela-server-build-split-assessment.md`: mục 6 bước 4 trỏ tới spec này. Mục 7 cập nhật phân tầng. Sửa lệnh `touch crates/vela-server/src/browser/mod.rs` trong "Cách đo lại", vì `browser` đã là crate.
- `GLOSSARY.md`: thêm **Model Ref**, sửa **Pool Model** (nếu có) thành "dòng `llm_gateway_models`".
- `AGENTS.md`: thêm `crates/llm-gateway` vào mục "Library crates".

## Issues

| # | Ticket | Blocked by |
| --- | --- | --- |
| 01 | [Các kiểu LLM xuống `llm-types`](issues/01-kieu-llm-xuong-llm-types.md) | — |
| 02 | [Crate `secrets`](issues/02-crate-secrets.md) | — |
| 03 | [Crate `llm-gateway` từ `services/llm_gateway`](issues/03-crate-llm-gateway.md) | 02 |
| 04 | [Wire HTTP và facade `Gateway` vào crate](issues/04-wire-va-gateway-facade.md) | 01, 03 |
| 05 | [`ModelRef` và bảng `llm_gateway_models`](issues/05-model-ref-va-bang-model.md) | 03, 04 |
| 06 | [Provider `gateway:` duy nhất ở vela-server](issues/06-provider-gateway-duy-nhat.md) | 04, 05 |
| 07 | [Inference API và admin dùng danh mục model](issues/07-inference-api-va-admin.md) | 06 |
| 08 | [Migration dữ liệu cũ](issues/08-migration-du-lieu.md) | 06, 07 |
| 09 | [Gỡ adapter `llm_gateway` cũ và cập nhật tài liệu](issues/09-go-adapter-cu-va-tai-lieu.md) | 07, 08 |

## Comments

### Review llm-gateway-crate (nhánh `feat/llm-gateway-review-fixes`)

Đã sửa (mỗi mục một commit; chi tiết trong Comments của từng ticket):

- **Tài liệu.** API Inference, hướng dẫn gateway, providers, README, CONTEXT, architecture, ADR 0169 mục 8, tham chiếu "mục 7.5" trong tài liệu đánh giá.
- **G5 cho Muse.** Model tắt không gọi được cả qua Muse (`stream`, `execute_operation`, route agent, `run_turn`, `submit`, `resume`). Test `g5_disabled_muse_model_is_refused_before_the_muse_transport` và `g5_disabled_model_is_refused_before_upstream`.
- **Model thêm sau khởi động.** Runtime `gateway:` được dựng ở lần dùng đầu qua `ProviderRuntimeManager` cho knowledge chat và kiểm tra nền (test `a_gateway_model_created_after_startup_is_acquired_without_restart`).
- **Test.** G6 (`g6_gateway_ref_reads_only_the_model_catalog`), G3 mở rộng sang `llm-types` và `secrets`, G1 so sánh endpoint, header và body giữa đường provider và facade.
- **Test-support.** `GatewayRecords` và `replace_records` gate sau feature; `leases` thành module riêng tư.
- **Override của route agent.** Khôi phục luật cũ (không kẹp, không kiểm effort), `CallMode.verbatim_overrides`.
- **Refusal.** `GatewayCallErrorKind::Refused` cho catalog refusal. Kiểm vendor giữ `Attempt(Rejected)`.
- **Xóa model có alias.** `409 gateway_model_aliased`.
- **Editor.** Khôi phục ba ô timeout; giữ `timeout_profile` và `options` khi lưu.
- **Code chết và trùng lặp.** Nhánh `pool:` chết; `as_config_string` đổi tên thành `to_binding_string`; chat và vision dùng chung `run_wire_call`; UI `llm_gateway` chết trong `ProviderCreatePage` và `ProviderDetailPage`; key i18n `conceptDesc` đổi nội dung.

Quyết định của chủ dự án (ghi nhận, không đổi hành vi): tên trần vẫn bị loại bỏ (`404 model_not_found`); dòng không chuyển được vẫn bị bỏ qua có cảnh báo và khởi động vẫn chạy.

Chưa làm (theo dõi sau): khối `supportsGatewayBinding` chết trong `ProviderCreatePage.vue` và `ProviderFormModal.vue`; `SecretString` trùng giữa `secrets` và `browser`; `leases/mod.rs` (807 dòng), `wire/codex.rs` (717), `wire/gemini.rs` (690), `app/inference_api/tests.rs` (656) vượt 400 dòng từ trước đợt này; đường không có `ProviderRuntimeManager` vẫn dùng catalog lúc khởi động.

Lệch khỏi brief, đã kiểm trong code: (1) pool không có tài khoản vốn đã ra `Provider`, va chạm thật là ref ghim `@account` không có tài khoản; (2) `GatewayCallStream.detail_sink` và các helper wire còn lại được vela-server dùng, nên giữ `pub`; (3) không gate được `GatewayRecords` bằng `#[cfg]` vì production dùng nó, nên dùng cách module riêng tư và re-export có điều kiện.
