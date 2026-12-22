# Provider `gateway:<ref>`: luồng hiện tại và kế hoạch triển khai

Status: proposed, 2026-12-21. Spec và tickets: `.scratch/gateway-provider/`.
Liên quan: [ADR 0169](adr/0169-llm-gateway-crate-and-single-provider.md) (một provider cho gateway), [ADR 0156](adr/0156-gateway-call-owns-refresh-and-failover.md) (Gateway Call), [ADR 0160](adr/0160-inference-api.md), [hướng dẫn Inference API](api/inference-api.md), [Provider health & usage](provider-health-and-llm-usage-design.md).

Tài liệu này gom mọi thứ cần để triển khai: luồng hiện tại, các invariant phải giữ, bảng lỗi, các bước triển khai cùng thứ tự làm, và các quyết định còn mở. Hướng dẫn cho client của `/v1` nằm ở [api/inference-api.md](api/inference-api.md).

## 1. Luồng hiện tại

### 1.1. Ba nhóm caller

```
Voice Session ──┐  session/admission/runtime_profile.rs
Inference API ──┤  services/inference_api/invoke.rs
                ▼
  ProviderRuntimeManager::acquire_gateway_until(snapshot "gateway:<ref>")
    → LlmRuntime (admission) → meter_llm(GatewayLlmProvider)
        → Gateway::open_chat(model, request, CallMode)

Agent route, News ──► ServerModelGateway → Route::GatewayModel → GatewayModelRoute
                      → GatewayLlmProvider dựng riêng (không admission, không meter_llm)
                      → open_chat_stream_call(strict, verbatim) → Observers riêng (usage, health)

Gateway::open_chat                                   crates/llm-gateway/src/gateway/
  → GatewayModels::served         đọc SQL; row không có hoặc tắt thì Refused (G5)
  → CallOptions::from_model       gộp tham số của request với row
  → run_wire_call                 ensure_bound_vendor → adapter_for(vendor)
  → GatewayLeases::run            lease → refresh 401 → failover trong pool → Account Health
  → WireAdapter::open_chat|vision anthropic, codex, gemini, copilot
```

Hai seam đang tốt và giữ nguyên:

- **`GatewayLeases::run`**: interface nhỏ là một closure `attempt(lease)`. Phía sau là refresh single-flight, failover, Committed Attempt và Account Health.
- **`WireAdapter`**: có 4 adapter. Trait nội bộ `WireOp` (`gateway/call.rs`) là điểm mở rộng khi cần thêm loại call mới, ví dụ speech qua OAuth account.

### 1.2. Inference API

```
POST /v1/chat/completions | /v1/responses            app/inference_api/
  request_id → DefaultBodyLimit 4 MiB → auth::authenticate (Bearer → Caller)
  translate::<format>::decode(body) → (model_id, LlmRequest, options)
  InferenceApi::resolve(model_id)                    alias → Model Ref → ApiModel
  InferenceApi::run(caller, model, request)          services/inference_api/
    acquire_gateway_until(snapshot) → ResourceLease + LlmRuntime
    provider.stream(request) → Gateway::open_chat(…, CallMode::default())
    → InferenceStream (giữ lease, ghi usage theo key đúng một lần)
  respond::respond(events, Encoder, stream?)         JSON hoặc SSE
```

### 1.3. Admin Web: chọn provider

```
GET background settings                   app/admin/background/settings.rs
  resolve_llm_provider_catalog → ResolvedLlmProvider (gateway: chỉ row đang bật)
  → llm_providers[].to_json_summary()     ref, name, source, model, tags, …
BackgroundAgentDetailPage.vue
  providerOptionsForAgent / providerOptionsForTag   lọc theo tag ở client
  → ProviderSelect.vue                     nhãn + health (useProviderHealth)
Health snapshot                            services/provider/health/
  ProductionProber::desired_provider: ProviderOrigin::Gateway → None
  → luôn Unsupported("provider_configuration_unavailable")
```

### 1.4. Voice Session

Khi device kết nối (admission):

```
database/identity/admission.rs  attach_gateway_snapshots
  binding "gateway:<ref>" của template → GatewayModels::get(ref)
  row bật → gateway_model_snapshot(row)   (revision = fingerprint của row)
session/admission/runtime_profile.rs  prepare
  acquire_gateway_until(snapshot) → ResourceLease, giữ suốt Voice Session
  → LlmRuntime(meter_llm(GatewayLlmProvider)), timeout = config.timeout_ms (luôn 60 s)
```

Mỗi round LLM của một turn:

```
session/actor/delivery.rs  start_llm_round
  LlmRequest { messages, tools, generation: None, UsageSource::Voice }
  llm_runtime.start_or_wait(identity, request, cancellation, now, deadline)
    permit ProviderWorkloadClass::Voice; hết chỗ thì chờ hoặc từ chối (ADR-0009)
workers/llm/mod.rs  start_with_permit → tokio task
  timeout(60 s, run_operation)
    provider.stream(request)
      → GatewayLlmProvider::stream → Gateway::open_chat(ref, req, CallMode::default())
          strict_completion = false
          served (SQL) → CallOptions → GatewayLeases::run (refresh, failover) → wire
    vòng lặp: TextDelta / ToolCall → actor
              Finished hoặc None → Finished
              Err → Failed { Stream }, mở stream lỗi → Failed { OpenStream }
  trả permit, gửi sự kiện kết thúc cho actor
```

Những phần đúng và cần giữ:

- Permit chỉ giữ trong một round. Vòng lặp tool lấy lại permit ngay.
- `CancellationToken` của turn được nối vào `select!`. Stream bị drop thì request HTTP cũng bị huỷ.
- Refresh và failover chỉ xảy ra trước khi stream mở, và nằm trong `GatewayLeases::run`. Voice không retry (ADR-0023).

## 2. Invariant phải giữ

1. **Voice và Inference API dùng chung runtime.** Cả hai gọi `acquire_gateway_until` với identity `gateway:<ref>` và revision là fingerprint của row. Cùng row thì cùng runtime.
2. **Lease giữ tới khi stream kết thúc.** `InferenceStream` sở hữu `ResourceLease`. Client ngắt kết nối thì stream bị drop, lease được trả, usage ghi `Failed`.
3. **Usage của Inference API ghi hai nơi.** `inference_api_usage_hourly` ghi theo key và model (`UsageRecorder`). `llm_usage_hourly` ghi theo provider với `UsageSource::InferenceApi` (`meter_llm`).
4. **Không retry ngoài gateway.** Failover giữa các account trong pool là việc của `GatewayLeases::run` (ADR 0156). Không caller nào thử lại hay đổi model.
5. **Lỗi trước byte đầu tiên là HTTP status. Lỗi sau byte đầu tiên đi trong stream** (Committed Attempt, ADR 0160 mục 8).
6. **Một câu trả lời chỉ được coi là xong khi upstream báo xong.** Stream của `GatewayLlmProvider` kết thúc bằng `Finished` hoặc `Err`, không bao giờ kết thúc im lặng. Voice, Inference API và agent route đều coi stream đóng trước `Finished` là lỗi (bước 9).

### 2.1. Hiện trạng cần biết

Các điểm dưới đây là trạng thái hiện tại, không phải invariant. Một số sẽ đổi theo các bước ở mục 4.

- **Giới hạn số call đồng thời dùng chung.** Voice xin permit `Voice` cho từng call qua `LlmRuntime::start_or_wait`. Inference API xin permit `Background` qua `LlmRuntime::admit_background` và giữ permit cùng lease tới khi stream kết thúc (bước 12). `/v1` không bao giờ dùng chỗ dành cho Voice. Hệ quả với mặc định `llm_concurrency = 2` nằm ở [api/inference-api.md](api/inference-api.md), mục 5.1.
- **Inference API có giới hạn thời gian theo row.** Watchdog trong `InferenceStream` áp `config.resolved_limits()` của row (bước 10, phần Inference API). Hết giới hạn thì stream kết thúc bằng lỗi `Timeout`.
- **Health của `gateway:<ref>` có hai nguồn.** Trên đường Voice và Inference API, nguồn duy nhất là `meter_llm`. Agent route ghi health riêng qua `Observers`.
- **Catalog được đọc nhiều lần mỗi request.** `CatalogCache::models` đọc mọi row và alias để so fingerprint. `Gateway::open_chat` đọc lại row qua `served`. Model bị tắt giữa hai lần đọc trả `503 model_unavailable`, không phải `404` (bước 8).
- **Stream bị cắt là lỗi với mọi caller** (bước 9). Adapter của `GatewayLlmProvider` phát `Err(Transient)` và ghi log `gateway_stream_truncated`. Voice ghi reason `transient`; `/v1` trả frame lỗi, hoặc `502 upstream_error` trước byte đầu tiên và với request không stream.

## 3. Bảng lỗi

Lỗi đi qua ba tầng: `GatewayCallError` → `LlmError` (`llm_gateway::llm_error`) → caller. Inference API dùng `map_llm_error` và `map_runtime_error`. Agent route dùng `From<LlmError> for CallFailure` và `model_call_error`.

| Nguồn | `LlmError` | Inference API | Health |
|---|---|---|---|
| `RuntimeError::Busy` (admission) | | 429 `rate_limited` | |
| `RuntimeError` khác | | 503 `model_unavailable` | |
| Hết Background slot (`try_admit`, Voice còn giữ chỗ) | | 429 `rate_limited` | |
| Không có Background slot (`llm_concurrency = 1`) | | 503 `model_unavailable` | |
| `NoLease::CoolingDown { retry_after_secs }` (cooldown nhỏ nhất của binding) | `RateLimited { retry_after }` | 429 + `Retry-After` | degraded |
| Upstream 429 | `RateLimited { retry_after }` | 429 + `Retry-After` | degraded |
| `Refused` (model không được serve), upstream 4xx khác | `Rejected` | 503 `model_unavailable` | |
| `NoLease::NeedsReauth`, upstream 401 sau refresh | `Unauthorized` | 503 `model_unavailable` | down |
| `NoLease::Unavailable`, upstream 5xx, lỗi mạng | `Transient` | 502 `upstream_error` | degraded, rồi down sau 2 lần |
| `Fatal`, timeout | `Failed`, `Timeout` | 502 `upstream_error` | |
| Vượt giới hạn thời gian của row (watchdog của Inference API) | `Timeout` | 502 `upstream_error` | không (usage ghi `Failed`) |

Voice không dùng cột Inference API. `run_operation` map `LlmError` sang `LlmFailureReason` (`RateLimited`, `Unauthorized`, `Rejected`, `Transient`, `TimedOut`; `Failed` thành `OpenStream` hoặc `Stream` theo `phase`), stream trả `None` trước `Finished` thành `Truncated`, và vượt Request Limits thành `TimedOut` (bước 10, 11).

Hai chỗ ADR 0160 không còn đúng vì ADR 0169 đã thay đổi:

- Tên model trần không còn được resolve (ADR 0160 mục 4).
- Catalog đọc từ `llm_gateway_models` thay cho bảng `providers` (ADR 0160 mục 10).

## 4. Các bước triển khai

Mỗi bước là một commit, hoặc một nhóm commit nhỏ. Mọi test chạy qua `scripts/agent-test.sh`. Số bước chỉ là tên để tham chiếu, không phải thứ tự làm. Thứ tự làm và phụ thuộc giữa các bước:

| Giai đoạn | Bước | Nội dung | Phụ thuộc |
|---|---|---|---|
| 1. Correctness | 9 | Stream bị cắt vẫn tính là xong: lỗi đúng sai, ảnh hưởng cả Voice lẫn Inference API. Làm trước hết | |
| 2. Voice | 10, 11 | Timeout và lý do lỗi của Voice | 11 sau 9 (dùng `Truncated`) |
| 3. Admin Web | 1, 2, 3 | Hiển thị trên Admin Web. Không đổi interface của gateway, làm song song được | |
| 4. Inference API | 4, 12 | Lỗi và admission của Inference API | |
| 5. Refactor | 5, 6, 8 | Không còn quyết định nào chặn (Q2, Q4 đã chốt). Bước 7 không làm | 6 sau 9 |

Số dòng trong tài liệu này có thể lệch theo thời gian. Khi lệch, tìm theo tên hàm đi kèm.

### Bước 1. Health của `gateway:<ref>` lấy từ trạng thái lease

**Vấn đề.** `ProductionProber::desired_provider` trả `None` cho `ProviderOrigin::Gateway` (`services/provider/health/production.rs`). Vì vậy mọi model gateway trong `ProviderSelect` hiện "● Chưa rõ" cho tới khi có traffic. Tooltip ghi "configuration unavailable", trong khi cấu hình không hỏng. Trong file này, `gateway_failure_kind` chỉ được biên dịch khi chạy test: đó là bản map cũ còn sót lại.

**Thay đổi.**

- `ProductionProber::new` nhận thêm `Arc<GatewayLeases>`. Có hai chỗ gọi: `app/state.rs:803` và `app/state.rs:1002`. Lấy giá trị từ `hub.leases()` hoặc `ProviderBuildContext.gateway`.
- `probe_provider` hiện chặn Gateway ở hai chỗ: `desired_provider` trả `None`, rồi một nhánh `ProviderOrigin::Gateway => return Unsupported { detail: None }` khi `inspect` runtime. `desired_provider` chạy trước, nên nhánh mới phải đặt ở đầu `probe_provider`, trước khi gọi `desired_provider`. Bỏ nhánh `Gateway` thứ hai, vì sau thay đổi này không còn tới được.
- Nhánh mới cho `ProviderOrigin::Gateway`:
  1. `parse_gateway_key`. Đọc row bằng `GatewayModels::get`, không dùng `served`: `served` ghi warning mỗi lần từ chối, mà probe chạy định kỳ.
  2. Không có row thì `Unsupported("provider_configuration_unavailable")`. Row tắt thì `Unsupported("provider_disabled")`.
  3. `GatewayLeases::probe(&model.binding())` map như sau. `probe` chọn account ở `LeaseMode::Normal`, nên có trả `CoolingDown`:

     | Kết quả probe | Outcome |
     |---|---|
     | `Ok` | `Success { latency_ms: None, detail: Some("lease_available") }` |
     | `CoolingDown` | `Failure { RateLimited }`, hiện `degraded`, vẫn chọn được |
     | `NeedsReauth` | `Failure { Unauthorized }`, hiện `down` |
     | `Unavailable` | `Failure { Unreachable }` |

- Thay `gateway_failure_kind` (chỉ có khi test) bằng hàm map `NoLease` → `HealthSignalKind` dùng trong production.

**Kiểm tra trước khi làm.** Xác nhận `sync_catalog` có nhận ref `gateway:` và truyền đúng cờ `enabled`. Nếu không, entry của gateway không bao giờ được probe.

**Test.** Thêm vào `production_tests.rs`. Có hai nhóm, vì hub không DB không đọc được catalog: `GatewayLeases::models()` báo lỗi ở mọi lần đọc khi hub không có database.

- Hàm map `NoLease` → outcome: unit test thuần, dùng hub không DB và `GatewayRecords` giả (`test-support`). Mỗi nhánh `NoLease` ra đúng outcome.
- Nhánh đọc row (không có row ra `provider_configuration_unavailable`, row tắt ra `provider_disabled`, row bật đi tiếp tới `probe`): cần DB test có bảng `llm_gateway_models`. Làm theo mẫu `services/provider/diagnostic/gateway_tests.rs`, nơi đã dựng `Database` và ghi row qua `GatewayModels`.

```bash
scripts/agent-test.sh targeted provider::health vela-server
```

**Xong khi.** Một model gateway có account `Active` hiện "● Hoạt động" trong `ProviderSelect` mà không cần call nào trước đó. Account cần đăng nhập lại thì hiện `down` với reason `unauthorized`.

**Lưu ý.** Probe này chỉ biết có lease trong RAM hay không, không biết upstream có trả lời được không. Signal từ traffic vẫn ghi đè như hiện nay.

### Bước 2. Dropdown nói lý do khi option không dùng được

**Vấn đề.** Ref đã lưu mà không có trong options thì hiện `gateway:cx/… (Không khả dụng)`. Có hai nguyên nhân khác nhau nhưng hiện giống hệt nhau:

- Row bị tắt hoặc xoá: `gateway_model_entries` chỉ lấy row đang bật.
- Row thiếu tag mà agent cần: `providerOptionsForAgent` / `providerOptionsForTag` lọc mất ở client.

**Thay đổi.**

- Backend `app/admin/background/settings.rs`: thêm row gateway đang tắt vào `llm_providers` dưới dạng summary có `"disabled": true`. Chỉ thêm ở JSON trả cho web. `resolve_llm_provider_catalog` và routing của `ServerModelGateway` giữ nguyên, nên model tắt vẫn không được gọi.
- Lựa chọn đang lưu phải tới được web. Hiện `valid_ref` (`settings.rs`) đổi ref không có trong catalog hoặc thiếu tag `chat` thành `DEFAULT_ORCHESTRATOR_PROVIDER_REF`, và `project_agents_json_with_skills` (`agent_settings/resolution.rs`) bỏ ref không `in_catalog`. Hai projection này trả ref đang lưu khi nó là row gateway đang tắt hoặc có trong catalog nhưng thiếu tag; ref không tồn tại vẫn rơi về mặc định. `resolve_effective_agents` không đổi.
- `api/types/agent-jobs.ts`: `BackgroundProviderOption` thêm `disabled?: boolean`.
- `pages/background/backgroundAgentUtils.ts`: `providerOptionsForAgent` và `providerOptionsForTag` giữ lại option đang được chọn dù thiếu tag, kèm `missing_tags: string[]`.
- `components/providers/ProviderSelect.vue`: `optionLabel` thêm hậu tố "đã tắt" hoặc "thiếu tag `vision`". Thêm khoá i18n vào `i18n/provider-select.ts`, cả en và vi.
- `BackgroundAgentDetailPage.vue`: khi option đang chọn là gateway và bị tắt hoặc thiếu tag, hiện link sang `LlmGatewayModelEditorPage` của row đó.

Phạm vi: các trang background agent trước. `TemplateFormDialog` và `KnowledgeSettingsPage` cũng dùng `ProviderSelect`. Chúng tự được nhãn mới, nhưng chưa có link.

**Test.** Vitest cho `backgroundAgentUtils` (option thiếu tag vẫn còn khi đang được chọn) và `ProviderSelect` (nhãn đã tắt, nhãn thiếu tag). Rust test cho settings: có row tắt mang `disabled: true`.

```bash
scripts/agent-test.sh web test
scripts/agent-test.sh targeted admin::background vela-server
```

**Xong khi.** Tắt một Gateway Model đang được agent dùng: dropdown hiện "tên model (model) · đã tắt", kèm link sửa. Bỏ tag `chat` khỏi model đó: dropdown hiện "thiếu tag `chat`".

### Bước 3. Model ngoài preset phải chọn tags rõ ràng

**Vấn đề.** Ở `pages/gateway/LlmGatewayModelEditorPage.vue`, model ID gõ tay hoặc `?preset=` không khớp preset nào thì `displayName = modelId` và tags giữ `['chat']`, không có gợi ý nào. Sau này model đó bị lọc khỏi dropdown của agent cần tag khác (bước 2).

**Thay đổi.**

- `isPresetModel = computed(() => currentPresets.value.some(p => p.model === modelId.value))`.
- Khi đang tạo model và `!isPresetModel`: hiện cảnh báo dưới nhóm Capability Tags: "Model ngoài preset: tags chưa xác định, kiểm tra trước khi lưu".
- Thêm `tagsConfirmed`. Nó thành `true` khi người dùng bấm `toggleTag` hoặc tick ô xác nhận. Nút Lưu bị khoá khi `isCreateMode && !isPresetModel && !tagsConfirmed`.
- Không đoán tags từ tên model. Không đổi gì ở chế độ sửa.

**Test.** Vitest: model ngoài preset thì nút Lưu bị khoá tới khi chạm vào tags; preset thì lưu được ngay.

```bash
scripts/agent-test.sh web test
```

### Bước 4. Lỗi của Inference API

**Vấn đề.**

- Account cần đăng nhập lại (`NeedsReauth`, hoặc 401 sau refresh) trả `502 upstream_error`. Lỗi này thuộc về server, client không làm gì được.
- `CoolingDown` trả 429 không có `Retry-After`, dù `AccountHealth::cooldown_remaining_secs` đã biết số giây.

**Thay đổi.**

- `services/inference_api/invoke.rs`, `map_llm_error`: `LlmError::Unauthorized` thành `InferenceError::Unavailable` (503). Key của client đã được xác thực ở `/v1`, nên `Unauthorized` ở đây luôn là account của gateway. Thay đổi này chỉ ảnh hưởng Inference API.
- `crates/llm-gateway/src/leases/mod.rs`: đổi `NoLease::CoolingDown` thành `CoolingDown { retry_after_secs: Option<u64> }`, mang số giây cooldown nhỏ nhất của các account trong binding. `llm_error.rs` chuyển giá trị này sang `RateLimited { retry_after_secs }`. Các file đang match `NoLease::CoolingDown`: `llm_error.rs`, `leases/mod.rs`, `hub/lease.rs`, `tests/gateway_call.rs`, `vela-server/src/services/task_flow/model_gateway/tests.rs`.
- Cập nhật bảng mã lỗi trong [api/inference-api.md](api/inference-api.md) và mục 3 của tài liệu này.

**Test.**

```bash
scripts/agent-test.sh targeted cooling_down llm-gateway
scripts/agent-test.sh targeted inference_api vela-server
```

**Xong khi.** Pool đang cooldown trả `429` có `Retry-After`. Account cần đăng nhập lại trả `503 model_unavailable`.

### Bước 5. Thu hẹp interface của `Gateway`

Thử xoá những thứ sau khỏi interface public. Caller ngoài crate duy nhất bị ảnh hưởng là `providers/llm/openai/responses.rs`, đang dùng `llm_gateway::wire::drain_next_sse_line`: re-export hàm đó ở gốc crate và đổi import.

| Thứ | Hiện trạng | Thay đổi |
|---|---|---|
| `open_chat_on_binding`, `vision(binding, opts)`, `CallOptions`, `ensure_bound_vendor`, `http_client` | Chỉ `gateway/chat.rs` dùng | `pub(crate)`; bỏ khỏi `pub use` trong `lib.rs` |
| `GatewayCallStream.detail_sink`, `wire::take_call_detail`, `wire::new_call_detail_sink` | Agent route tự rút chi tiết lỗi (`task_flow/model_gateway/collect.rs`) và tự dựng sink rỗng cho direct route (`route.rs`) | Sink thành field riêng; thêm `GatewayCallStream::failure_detail()` và một constructor cho stream không qua gateway; `wire` thành `pub(crate)`, re-export `drain_next_sse_line` |
| `LlmGatewayHub::run` (`hub/call.rs`) | Chỉ chuyển tiếp sang `leases.run`. Không có caller trong production; `src/tests/gateway_call.rs` gọi nó ở 3 test | Xoá; các test đó gọi thẳng `hub.leases().run` |
| Các hàm ghim account: `GatewayLeases::pin`, `run_pinned`, `acquire_account_for_polling` (ở `leases` và `hub`), field `GatewayCallStream.account_key` | Không có caller trong production; `src/tests/gateway_call.rs` có 1 test cho `run_pinned`. Người dùng duy nhất dự kiến (Job Session của Muse) đã bị gỡ bởi ADR 0170 | Xoá cả nhóm và test của nó (Q4), cùng `LeaseMode::Polling` chỉ `pin` dùng. Không đụng `GatewayPin` (`hub/pins.rs`): đó là ref `@account`, vẫn đang dùng. Sửa [ADR 0156](adr/0156-gateway-call-owns-refresh-and-failover.md) mục 5 (bỏ `run_pinned`, `pin` khỏi danh sách interface) trong cùng commit |

Không đổi hành vi. Interface còn lại của data plane là `Gateway::new`, `with_endpoint`, `open_chat(ModelRef, …)`, `vision_model(ModelRef, …)`.

```bash
scripts/agent-test.sh package llm-gateway
scripts/agent-test.sh targeted model_gateway vela-server
scripts/agent-test.sh check
```

### Bước 6. `CallMode` nói ý định, không nói cờ

**Vấn đề.** `CallMode` có ba cờ bool, mỗi cờ là chính sách của đúng một caller:

- `strict_completion` và `verbatim_overrides`: của agent route.
- `force_reasoning`: của `LlmOperation::Chat { reasoning: true }`.

Kết quả là có hai luật gộp tham số cho cùng một row: `effective_generation` có giới hạn, `verbatim_generation` thì không.

Khác biệt thực tế giữa hai luật nhỏ hơn tên gọi. Agent route (`task_flow/model_gateway/convert.rs`) gửi ba override:

- `temperature` đã bị giới hạn 0–2 ngay trong `convert.rs`, nên tương đương mức trần 200 của `effective_generation`.
- `reasoning_effort` được chuyển từ một enum, nên luôn là giá trị hợp lệ.
- `max_output_tokens` là chỗ duy nhất khác. Với `effective_generation`, giá trị này bị giới hạn theo `max_tokens` và `context_limit_tokens` của row; với `verbatim_generation` thì không.

Sau bước 9, mọi caller đều chạy strict, nên `strict_completion` bỏ được khỏi `CallMode` và luôn bật trong gateway. Ngoại lệ là chỗ gọi `vision`, vốn không dùng stream.

Hướng đã chọn (Q2): dùng `effective_generation` cho mọi caller, bỏ `verbatim_overrides` và `verbatim_generation`. Sau bước 9, `CallMode` chỉ còn `force_reasoning`. Các file liên quan: `gateway/options.rs`, `providers/gateway_llm.rs`, `task_flow/model_gateway/gateway.rs`, `tests/call_options.rs`.

**Kiểm tra trước khi làm.** Liệt kê các row `llm_gateway_models` mà agent route đang dùng và có `max_tokens` hoặc `context_limit_tokens` đặt thấp có chủ ý. Với các row đó, trần của row sẽ bắt đầu cắt `max_output_tokens` của agent. Nếu có, nâng trần của row trước khi đổi luật.

### Bước 7. Agent route đi qua runtime manager (không làm)

**Ý định ban đầu.** `GatewayModelRoute::new` tự dựng `GatewayLlmProvider`, nên agent route không chịu admission của `LlmRuntime` và không qua `meter_llm`. Đề xuất là cho nó lấy runtime bằng `acquire_gateway_until`, giống Voice và Inference API, rồi bỏ phần usage và health của `Observers`.

**Quyết định (Q3): không làm.** Chi phí lớn hơn lợi ích:

- **Admission làm hẹp quota.** Agent route sẽ tranh quota toàn server với `/v1` (bước 12, "Hệ quả với cấu hình mặc định"). Với `llm_concurrency = 2` mặc định, agent job và `/v1` cộng lại chỉ còn 1 chỗ, trong khi hiện nay agent route không bị giới hạn ở tầng này.
- **Lợi ích về mã nguồn gần như bằng 0.** `Observers` ngắn (khoảng 90 dòng), đã dùng chung cách phân loại với `meter_llm` (`metered::classify`), và vẫn phải giữ cho Direct route.
- **Mất tín hiệu.** `Observers` ghi cả những lỗi mà `meter_llm` không thấy: timeout của watchdog phía agent và `CallFailure::protocol`.
- **Mất chi tiết lỗi.** `collect.rs` đặt `failure.detail` từ `take_call_detail`, và `model_gateway/mod.rs` lưu nó theo task (`details.store_for_current_task`). `LlmRuntime` chỉ trả `Arc<dyn LlmProvider>`, nên đi qua nó là mất chi tiết này. Giữ lại thì phải mở rộng trait chung của mọi LLM provider, hoặc để runtime giữ kiểu cụ thể của `GatewayLlmProvider`.

Nếu sau này vẫn cần admission cho agent route, cách rẻ nhất là xin permit `Background` trực tiếp trong `GatewayModelRoute`, không đi qua `LlmRuntime`. Cách đó giữ nguyên `Observers` và `detail_sink`.

### Bước 8. Số lần đọc catalog mỗi call

Chỉ làm khi số đo cho thấy cần. Trước hết đo thời gian `GatewayModels::served` trên hot path của voice. `served` là một lần tra theo khoá trên SQLite, nên nhiều khả năng không đáng kể. Nếu đáng kể:

- Đặt snapshot catalog trong RAM ở `LlmGatewayHub` hoặc `GatewayLeases`, invalidate khi admin ghi row. Không đặt ở `GatewayModels`: đó là một handle không có trạng thái, bọc một `Option<SqlitePool>` và được dựng mới ở 11 chỗ.
- `CatalogCache` của Inference API dùng lại snapshot đó thay vì tự đọc và fingerprint.

Doc "zero-SQL" của `crates/llm-gateway/src/lib.rs` nói về lease acquisition, vẫn hoàn toàn nằm trong RAM, nên không sai. Nếu làm bước này, chỉ cần thêm một câu nói catalog đọc từ đâu.

### Bước 9. Stream bị cắt không được tính là xong

**Vấn đề.** Voice và Inference API gọi `GatewayLlmProvider::stream`, tức là `CallMode::default()` với `strict_completion = false`. Ở chế độ này, wire vẫn phát `Finished` khi upstream đóng stream sớm:

- `wire/anthropic.rs`, `open_sse_stream`: thiếu `message_stop` vẫn phát các tool call đang dở (có thể chưa đủ arguments) rồi `Finished`.
- `wire/gemini.rs`, `open_sse_stream`: payload `error` giữa stream bị bỏ qua; không có `finish_reason` vẫn phát `Finished`.
- `wire/codex.rs`, `open_sse_stream_internal`: `response.incomplete` mà đã có text hoặc tool thì vẫn tính là thành công.

Ở chế độ strict, anthropic và gemini kết thúc stream mà không phát gì (stream trả `None`, không có `Err`). Codex thì phát `Err(LlmError::Failed)`.

Ba chỗ ở caller còn biến stream kết thúc im lặng thành thành công:

- `workers/llm/mod.rs`, `run_operation` của Voice: `Some(Ok(Finished)) | None => Finished`.
- `workers/llm/mod.rs`, `LlmDiagnosticOperation` (nút test provider trên Admin): `Some(Ok(Finished)) | None => return Ok(text)`.
- `app/inference_api/respond.rs`, `respond`: `None` gọi `encoder.finish()`, nên client nhận một câu trả lời hoàn chỉnh. Việc này xảy ra ở cả event đầu tiên (stream rỗng thành một câu trả lời rỗng hợp lệ) lẫn giữa stream. Riêng usage thì ghi `Failed`, vì `InferenceStream` không thấy `Finished`.

Hệ quả: Voice đọc ra một câu trả lời cụt và lưu nó vào lịch sử như một Delivered Assistant Response. Client của `/v1` nhận `finish_reason: stop` cho một câu trả lời cụt. Agent route không gặp lỗi này vì nó chạy strict và coi `None` là lỗi.

**Thay đổi.**

1. **Gateway luôn báo rõ.** `GatewayLlmProvider::stream` dùng `strict_completion: true`, và bọc stream bằng một adapter nhỏ: stream kết thúc mà chưa có `Finished` thì phát `Err(LlmError::Transient)` trước khi kết thúc, và ghi log `gateway_stream_truncated`. Dùng `Transient` chứ không dùng `Failed`, vì `metered::classify` map `Failed` thành `Unreachable`; stream bị cắt là lỗi upstream tạm thời (`UpstreamError`). Vì vậy với gateway, Voice ghi lý do `transient`, còn `Truncated` chỉ đến từ provider khác kết thúc bằng `None`. Adapter này đặt ở `providers/gateway_llm.rs`. Nó dựa vào chi tiết lỗi trong sink của wire (hiện là `take_call_detail`; sau bước 5 là `failure_detail()`) để ghi log.
2. **Voice không đoán.** `run_operation` map `None` thành `Failed { reason: Truncated }` (biến thể mới của `LlmFailureReason`), không còn là `Finished`. Phần text đã phát ra loa thì không thu hồi được (ADR-0031). Nhưng turn phải kết thúc bằng lỗi qua đường lỗi hiện có (`on_llm_event` → `fail_speech_delivery()`), và không được lưu thành Delivered Assistant Response.
3. **Inference API báo lỗi trong stream.** Ở `respond`, `None` mà chưa thấy `Finished` thì gọi `encoder.fail(…)` (`upstream_error`) thay vì `encoder.finish()`. Nếu `None` đến ngay ở event đầu tiên thì trả HTTP `502 upstream_error`, vì chưa có byte nào được gửi (invariant 5). Nhánh không stream cũng vậy: `None` chưa thấy `Finished` trả `502` thay vì JSON hoàn chỉnh. Sau thay đổi 1, hai trường hợp này chỉ còn là đường phòng thủ.
4. **Diagnostic cũng không đoán.** `LlmDiagnosticOperation` coi `None` là lỗi, giống thay đổi 2.

**Codex `response.incomplete` (Q7, đã quyết định).** Giữ strict như hiện nay: `response.incomplete` luôn là lỗi, như agent route đang chạy. Client `/v1` không thể gây ra `response.incomplete` bằng `max_tokens`, vì wire codex không gửi `max_output_tokens` lên upstream (`build_responses_body`). Hai thiếu sót liên quan nằm ngoài phạm vi bước này (mục 6): `/v1` không có `finish_reason: length`, và wire codex bỏ qua `max_tokens`.

**Kiểm tra trước khi làm.** Các LLM provider khác chạy qua `LlmRuntime` (adapter `openai`, `opencode_free`, bridge của crate `llm` trong `providers/llm/mod.rs`) có luôn phát `Finished` hay không. Provider nào kết thúc bằng `None` khi thành công sẽ bị thay đổi 2 coi là lỗi. Nếu có provider như vậy, sửa nó phát `Finished` ngay trong cùng commit.

**Test.**

- `llm-gateway`: fixture SSE bị cắt cho từng wire (anthropic thiếu `message_stop`, gemini thiếu `finish_reason`, codex `response.incomplete`). Với strict, stream không có `Finished`.
- `vela-server`: `GatewayLlmProvider::stream` trên upstream bị cắt trả `Err` ở cuối stream. `run_operation` với stream kết thúc bằng `None` trả `Failed { Truncated }`. `LlmDiagnosticOperation` với stream kết thúc bằng `None` trả lỗi. Inference API stream bị cắt gửi frame lỗi rồi `[DONE]`; stream rỗng trả `502`.

```bash
scripts/agent-test.sh targeted strict llm-gateway
scripts/agent-test.sh targeted gateway_llm vela-server
scripts/agent-test.sh targeted workers::llm vela-server
scripts/agent-test.sh targeted inference_api vela-server
```

**Xong khi.** Upstream đóng stream giữa câu trả lời thì: Voice kết thúc turn bằng lỗi và không thêm câu cụt vào lịch sử; `/v1` stream nhận frame lỗi thay vì `finish_reason: stop`.

### Bước 10. Timeout của Voice theo row

**Vấn đề.**

- `gateway_model_config` luôn đặt `timeout_ms = default_llm_timeout_ms()` (60 s). `materialize_gateway_model` truyền giá trị này vào `LlmRuntime` làm timeout tổng (`providers/gateway_model.rs`, `LlmRuntime::new_with_admission`). `first_byte_ms`, `idle_ms`, `max_total_ms` của row không được dùng cho Voice.
- `GatewayLlmProvider` chỉ dùng các giá trị đó để tính read timeout của HTTP: max(`first_byte`, `idle`) + 30 s. Với profile Standard là 150 s, lớn hơn cả 60 s, nên trên thực tế không bao giờ kích hoạt.
- Voice không có giới hạn thời gian tới token đầu tiên. Upstream treo thì người dùng chờ đủ 60 s.
- Inference API gọi `provider.stream` ngoài `LlmRuntime`, nên không có timeout tổng nào. Stream chỉ dừng khi một lần đọc vượt 150 s.

**Quyết định (Q5).** Voice có trần riêng. Row chỉ được làm giới hạn chặt hơn, không được nới ra:

| Giới hạn | Voice dùng | Nguồn của trần |
|---|---|---|
| `first_byte` | min(row, 30 s) | profile `Interactive` (`providers/llm/timeout.rs`) |
| `idle` | min(row, 30 s) | profile `Interactive` |
| `max_total` | min(row, `timeout_ms`, 60 s) | hằng số `VOICE_MAX_TOTAL` (`providers/gateway_model.rs`) |

Lý do:

- ADR 0132 đã quyết định Voice giữ deadline phản hồi của tầng worker. Row thì dùng chung với agent route và Inference API: profile Standard cho tổng 600 s, Agentic cho 1 800 s. Nới theo row sẽ làm một người đang đứng nghe phải chờ tới 10 phút.
- Trần `first_byte`/`idle` lấy từ profile `Interactive`. Trần tổng là `VOICE_MAX_TOTAL` = 60 s, vì `timeout_ms` của row cho tới 600 s nên không thể dùng làm trần một mình. Voice cũng không bao giờ phải chờ lâu hơn hiện nay.
- Hai phương án bị loại:
  - Dùng nguyên row: lý do như trên.
  - Chỉ giữ tổng 60 s: upstream treo vẫn bắt người dùng chờ đủ 60 s.

Hệ quả cần biết: model reasoning cần hơn 30 s mới ra token đầu tiên sẽ làm turn của Voice thất bại. Model gắn cho Voice nên đặt `reasoning_effort` thấp.

**Thay đổi.**

- `LlmRuntime` giữ `RequestLimits` thay cho một `Duration`. Provider khác giữ hành vi cũ: `first_byte = idle = max_total = timeout_ms`.
- `materialize_gateway_model` tính limits của Voice theo bảng trên. Trần lấy bằng `resolve(Some(TimeoutProfile::Interactive), CustomLimits::default(), 0)`, rồi lấy min với `config.resolved_limits()`; riêng `max_total` lấy thêm min với `config.timeout_ms` và `VOICE_MAX_TOTAL` (60 s).
- `run_operation` áp ba giới hạn, thay cho `tokio::time::timeout` đang bọc ngoài nó trong `start_with_permit` (một watchdog). `first_byte` và `max_total` tính từ trước `provider.stream()`, nên gồm cả refresh và failover lúc mở stream. `LlmRuntime::invoke` dùng `max_total`. Việc gửi event cho session cũng chờ tới `max_total`: session giữ event khi speech output đầy, nên không để `route.send` chờ vô hạn; `idle` không áp lên lúc gửi vì khi đó stream không được đọc. Hết `first_byte` mà chưa có `TextDelta` hoặc `ToolCall` thì `Failed { TimedOut }`. Khoảng lặng giữa hai event như vậy vượt `idle` thì cũng `Failed { TimedOut }`. `Activity` **không** được tính là có hoạt động (ADR 0132: Voice bỏ qua `Activity` để giữ deadline phản hồi).
- Inference API không phải Voice, nên dùng nguyên `config.resolved_limits()` của row. Watchdog đặt trong `InferenceStream`, và ở đây `Activity` có được tính là hoạt động, giống agent route. Hết giới hạn thì stream kết thúc bằng lỗi `Timeout`, đi theo đường lỗi giữa stream.

**Test.**

- `workers/llm/tests.rs`:
  - Provider giả không trả byte nào thì fail sau `first_byte`.
  - Provider chỉ phát `Activity` cũng fail sau `first_byte`.
  - Dừng giữa chừng thì fail sau `idle`.
  - Có delta đều đặn thì không bị cắt trước `max_total`.
- `gateway_model_tests.rs`: row profile Standard ra limits của Voice là 30/30/60 s; row có `first_byte_ms = 10_000` thì Voice dùng 10 s.

```bash
scripts/agent-test.sh targeted workers::llm vela-server
scripts/agent-test.sh targeted gateway_model vela-server
scripts/agent-test.sh targeted inference_api vela-server
```

**Xong khi.** Upstream không trả token nào thì Voice báo lỗi sau 30 s thay vì 60 s. Không row nào làm Voice chờ quá 60 s.

### Bước 11. Voice biết lý do lỗi

**Vấn đề.** `run_operation` gộp mọi lỗi thành `OpenStream` hoặc `Stream`. `LlmFailureReason` chỉ có `OpenStream`, `Stream`, `TimedOut`. Voice không phân biệt được rate limit, account cần đăng nhập lại hay model bị tắt. Log và câu nói với người dùng giống nhau cho mọi trường hợp. Row bị tắt giữa session thì mọi turn sau đó đều thất bại với cùng một lỗi chung, cho tới khi device kết nối lại.

**Thay đổi.**

- `LlmFailureReason` mang thêm phân loại lấy từ `LlmError`: `RateLimited`, `Unauthorized`, `Rejected` (model không được serve hoặc upstream từ chối), `Transient`, `Truncated` (bước 9). Giữ kiểu `Copy`, không mang text của upstream.
- `run_operation` map `Err(LlmError)` khi mở stream và khi đang stream sang các lý do trên: `RateLimited`, `Unauthorized`, `Transient` giữ tên; `Rejected` và `UnsupportedCapability` → `Rejected`; `Timeout` → `TimedOut`; `Failed` và `ToolOutcomeUnknown` → `OpenStream` hoặc `Stream` theo phase. Log `llm_stream_failed` ghi đúng reason và `phase`.
- Bước này chỉ sửa log và telemetry. Session actor nhận `Failed` trong `on_llm_event` rồi gọi `fail_speech_delivery()`; hiện không có cơ chế đọc câu báo lỗi cho người dùng, nên việc nói khác nhau theo lý do ("dịch vụ đang quá tải" khác "model không còn khả dụng") nằm ngoài phạm vi (mục 6).

**Test.** `workers/llm/tests.rs`: provider giả trả từng loại `LlmError` thì ra đúng `LlmFailureReason`.

```bash
scripts/agent-test.sh targeted workers::llm vela-server
scripts/agent-test.sh targeted session::actor vela-server
```

### Bước 12. Inference API xin permit của `LlmRuntime`

**Vấn đề.** Voice xin permit cho từng call (`start_or_wait`, `ProviderWorkloadClass::Voice`). Inference API lấy `runtime.provider()` rồi gọi thẳng `stream` (`services/inference_api/invoke.rs`), không xin permit. `RuntimeError::Busy` của `acquire_gateway_until` là hàng chờ của runtime manager, không phải giới hạn số call. Vì vậy số request `/v1` chạy đồng thời không có giới hạn nào.

Lease của gateway **không** độc quyền. `GatewayLeases::select` không đếm số call đang chạy trên một account, nên nhiều call dùng chung một account cùng lúc được. `NoLease` chỉ đến từ trạng thái của account: cooldown, cần đăng nhập lại, hoặc bị tắt. Rủi ro thật là:

1. Nhiều request `/v1` dồn vào cùng pool.
2. Upstream trả 429, Account Health đặt cooldown cho account.
3. Voice đến sau nhận `NoLease::CoolingDown` (`RateLimited`). Voice không retry (ADR-0023), nên turn thất bại.

Giới hạn số call đồng thời của `/v1` làm giảm khả năng xảy ra bước 2, chứ không loại bỏ hẳn: upstream còn có quota theo phút hoặc theo ngày.

**Quyết định (Q6).** Không cần thêm cơ chế mới. Phần dành riêng cho Voice đã có sẵn; Inference API chỉ cần xin permit với class `Background`.

Những gì đã có trong code:

- Mọi quota LLM đều dành 1 chỗ cho Voice (`VOICE_RESERVED_CAPACITY = 1`). Điều này đúng cả với `CapacityPlan::admission`, lẫn hai quota mà runtime manager dựng (`services/provider/runtime/registry/admit.rs`): quota theo model và quota toàn cục theo loại provider, cả hai đều là `ProviderRuntimeAdmission::new(total, 1)`.
- `Background` chỉ được dùng tới `total - reserved_voice` chỗ, kể cả khi không có Voice nào đang chạy (`workers/admission/mod.rs`, `try_admit`).
- Khi có Voice đang chờ, `Background` và `Diagnostic` bị từ chối để nhường chỗ (W2).

Như vậy, khi `/v1` xin permit `Background`, nó không bao giờ chiếm được chỗ cuối cùng của Voice, ngay cả khi Voice đang rảnh. Đây chính là phương án (b), lấy từ cơ chế sẵn có. Phương án (a), chỉ dựa vào ưu tiên khi Voice đang chờ, bị loại: `/v1` có thể giữ hết permit, và Voice mới vào chỉ được chờ `voice_admission_wait_ms` (mặc định 1 s) trước khi bị từ chối.

**Thay đổi.**

- `LlmRuntime` thêm `admit_background() -> Result<ProviderCapacityPermit, ProviderAdmissionError>`, theo mẫu `admit_diagnostic`, gọi `try_admit(ProviderWorkloadClass::Background)`.
- `InferenceApi::start` xin permit trước khi gọi `stream`. `InferenceStream` giữ permit cùng với `ResourceLease`, và trả cả hai khi stream kết thúc hoặc bị drop. Hết permit thì `429 rate_limited`, giống `RuntimeError::Busy` hiện nay.
- Trường hợp biên `limits.llm_concurrency = 1`: `has_background_capacity()` là `false`, nên `/v1` không bao giờ có chỗ. Khi đó trả `503 model_unavailable` thay vì 429, vì client có thử lại cũng vô ích. Thêm một `CapacityWarning` lúc khởi động khi `api.inference_api_enabled` bật mà `llm_concurrency < 3`: bằng 1 thì `/v1` không bao giờ chạy được, bằng 2 thì `/v1` chỉ chạy được 1 stream trên cả server (xem hệ quả bên dưới).
- `Background` dùng chung bộ đếm với `Diagnostic` (nút test provider trên Admin). Hai thứ đó tranh nhau phần ngoài chỗ dành cho Voice. Chấp nhận được, vì Diagnostic hiếm khi chạy.

**Hệ quả với cấu hình mặc định.** Permit bị giới hạn ở hai tầng cùng lúc: quota theo model và quota chung của loại provider LLM (`registry/admit.rs`, `quota.composed(global)`). Cả hai đều lấy từ `limits.llm_concurrency` (`CapacityPlan::logical` và `global`), mặc định là **2**. Quota chung dùng cho mọi LLM provider của server, không riêng một Gateway Model. Như vậy, với cấu hình mặc định:

- Toàn bộ Inference API chỉ chạy được **1 stream cùng lúc trên cả server**, cho mọi Gateway Model cộng lại.
- Stream đó còn tranh chỗ với các LLM call `Background` khác và với Diagnostic.
- `try_admit` tính `used = voice + diagnostic`, nên chỉ cần một Voice LLM call đang chạy ở bất kỳ đâu là `/v1` nhận 429, không chỉ khi có Voice đang chờ. Ngược lại, một stream `/v1` đang mở làm Voice còn 1 chỗ thay vì 2.
- Một stream `/v1` dài (reasoning, hàng phút) giữ chỗ duy nhất đó suốt thời gian chạy.

Đây là thay đổi hành vi lớn so với hiện nay (không giới hạn). Trước khi bật, cần chọn một trong hai:

- Ghi rõ trong [api/inference-api.md](api/inference-api.md) rằng muốn `/v1` chạy song song thì phải tăng `limits.llm_concurrency`, và dựa vào cảnh báo lúc khởi động nói ở trên.
- Hoặc tăng giá trị mặc định của `llm_concurrency`. Cách này cũng nới giới hạn cho các LLM provider khác, nên cần xem lại `CapacityPlan`.

**Test.**

- Quota `total = 2`: một stream `/v1` đang mở thì request `/v1` thứ hai nhận 429, còn Voice vẫn vào được ngay.
- Có Voice đang chờ thì `/v1` bị từ chối.
- `llm_concurrency = 1` thì `/v1` nhận 503 và có warning lúc khởi động.
- Hai Gateway Model khác nhau, `llm_concurrency = 2`: một stream `/v1` đang mở trên model A thì request `/v1` trên model B nhận 429 (quota chung).

```bash
scripts/agent-test.sh targeted inference_api vela-server
scripts/agent-test.sh targeted workers::admission vela-server
scripts/agent-test.sh targeted capacity vela-server
```

**Xong khi.** Số LLM call `Background` đồng thời, gồm cả stream `/v1`, không vượt `llm_concurrency - 1` trên cả server, và Voice luôn còn ít nhất một chỗ. Tài liệu Inference API ghi rõ giới hạn này.

## 5. Quyết định còn mở

| # | Câu hỏi | Lựa chọn | Ảnh hưởng |
|---|---|---|---|
| Q1 | Bước 4: `NoLease::Unavailable` có tách khỏi `Transient` không? Lỗi này chỉ xảy ra lúc lấy lease lần đầu, khi binding không có account nào được cấu hình hoặc bật. Khi failover đã thử hết account, `run` trả lỗi của lần thử cuối, không phải `Unavailable`. Đây là lỗi cấu hình, nên 503 đúng nghĩa hơn 502 | (a) Giữ 502. (b) Thêm biến thể `LlmError` mới để Inference API trả 503 | (b) đụng 9 file đang match `LlmError::Transient` và cách phân loại health. Ưu tiên thấp: sau bước 1, Admin Web đã hiện trạng thái này qua probe (`Unavailable` → `Unreachable`) |

Đã quyết định:

| # | Câu hỏi | Quyết định | Chi tiết |
|---|---|---|---|
| Q5 | Voice dùng timeout của row nguyên vẹn, hay có trần riêng? | Trần riêng: `first_byte` = min(row, 30 s), `idle` = min(row, 30 s), `max_total` = min(row, 60 s); `Activity` không được tính là hoạt động | Bước 10 |
| Q6 | Có dành riêng capacity cho Voice trên runtime của gateway không? | Có, bằng cơ chế sẵn có: Inference API xin permit `Background`, vốn không bao giờ chiếm chỗ dành cho Voice | Bước 12. Với `llm_concurrency` mặc định (2), `/v1` chỉ còn 1 chỗ trên cả server |
| Q7 | Codex `response.incomplete` là lỗi hay là kết thúc hợp lệ? | Lỗi, như strict hiện nay | Bước 9. Client không gây ra trường hợp này bằng `max_tokens`, vì wire codex không gửi `max_output_tokens` |
| Q2 | Luật gộp tham số của agent route | Dùng `effective_generation` cho mọi caller, bỏ `verbatim_overrides`. Không dùng `CallIntent`: sau bước 9, `CallMode` chỉ còn một cờ | Bước 6. Đổi duy nhất: `max_output_tokens` của agent bị giới hạn theo row. Đúng thiết kế, vì Voice và `/v1` đã bị giới hạn như vậy; agent route là ngoại lệ duy nhất vượt được trần |
| Q3 | Cách giữ chi tiết lỗi khi agent route đi qua `LlmRuntime` | Không đi qua `LlmRuntime`: bỏ bước 7 | Bước 7. Không mở rộng trait `LlmProvider`, không đổi `Observers` |
| Q4 | Các hàm ghim account không có caller | Xoá cả nhóm: `pin`, `run_pinned`, `acquire_account_for_polling` (cả hai bản), `GatewayCallStream.account_key`, cùng test `run_pinned` | Bước 5. Người dùng duy nhất là Job Session của Muse, đã bị gỡ bởi [ADR 0170](adr/0170-remove-muse.md). Phải sửa ADR 0156 mục 5 cùng commit. Dựng lại sau này cần thêm lại `LeaseMode::Polling` (bỏ qua cooldown) cùng `pin`; `select` vẫn là điểm vào |

## 6. Ngoài phạm vi

- Thêm loại call mới qua gateway (TTS/ASR trên OAuth account). Điểm mở rộng là `WireOp` + method của `WireAdapter`, và `Gateway` có thêm đúng một method.
- Failover giữa các model hoặc giữa các pool (ADR 0160, Considered Options).
- Quota hoặc rate limit theo Inference API Key.
- Voice đọc câu báo lỗi khác nhau theo lý do lỗi: session actor chưa có cơ chế đọc câu báo lỗi (bước 11 chỉ sửa log).
- `/v1` không bao giờ trả `finish_reason: length`. `openai_chat.rs` chỉ trả `stop` hoặc `tool_calls`, kể cả khi anthropic báo `stop_reason: max_tokens` hay gemini báo `finishReason: MAX_TOKENS`. Sửa việc này cần thêm lý do dừng vào `LlmEvent::Finished` cho mọi wire.
- `continuation_key` trong `LlmOperation::VideoGeneration` không còn provider nào đọc: provider `openai` bỏ qua nó (`..`), còn `gateway:` không hỗ trợ video. Nó được truyền xuyên suốt từ `video/create.rs` qua `media_backend.rs`. ADR 0170 cố ý giữ lại các cột liên quan của orchestrator (`remote_session_id`, `continuation_key`), nên đây là việc dọn riêng.
- Wire codex bỏ qua `max_tokens`: `build_responses_body` không gửi `max_output_tokens` lên upstream.

## 7. Số đo số lần đọc catalog (bước 8, ticket 06)

Đo 2026-12-21 trên Apple M1 Pro, 8 CPU, 16 GB RAM, macOS 27.0. SQLite file thật, migrate bằng `Database::connect` của vela-server. Benchmark tạm, không commit. Mỗi số là trung bình 2000 lần gọi sau 200 lần khởi động. DB ở page cache nóng, không có tải đồng thời.

| Số row `llm_gateway_models` | `GatewayModels::served` (Voice, mỗi round) | `InferenceApi::models()` (`CatalogCache`, mỗi call `/v1`) | `GatewayModels::list()` |
|---|---|---|---|
| 5 | 84 µs | 211 µs | 127 µs |
| 200 | 84 µs | 2,6 ms | 2,2 ms |

Kết luận: **không làm snapshot**, không đổi `CatalogCache`, không đổi doc `lib.rs`.

- `served` là một lần tra theo unique key. Chi phí ~84 µs không phụ thuộc số row. Thời gian tới token đầu tiên của một round LLM qua mạng thường vài trăm ms (ước lượng, không đo ở đây), nên `served` dưới 0,1%.
- `CatalogCache::models` với catalog thực tế (vài row) là ~0,2 ms, dưới 0,1% cùng ngưỡng đó. Với 200 row là 2,6 ms, khoảng 1%. Một deployment thực tế không có catalog cỡ đó.
- Phần lớn chi phí của `CatalogCache::models` nằm ở `list()` và ở fingerprint `format!("{rows:?}")`, không ở tra SQL. Nếu catalog lớn lên, chỗ đáng xem là fingerprint, không phải snapshot.

Giới hạn: không đo TTFT thật (không có upstream trong phép đo); so sánh dựa trên ước lượng. Không đo dưới tải đồng thời.
