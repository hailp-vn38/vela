# Provider Health và LLM Usage Ledger: thiết kế

Status: Implemented, 2026-11-17. Quyết định được ghi tại [ADR 0151](adr/0151-in-memory-provider-health-and-usage-based-probe-schedule.md) và [ADR 0152](adr/0152-llm-usage-ledger-hourly-aggregates.md).
Spec và tickets: [.scratch/provider-health-llm-usage/spec.md](../.scratch/provider-health-llm-usage/spec.md).

## 1. Vấn đề trước triển khai

- Admin không biết một Provider Instance còn dùng được hay không. Chỉ có các Provider Diagnostic thủ công (`POST /api/admin/providers/{key}/test/{llm,tts,asr,vad}` trong `app/admin/providers/diagnostics.rs`). `RuntimeState` (`services/provider/runtime/status.rs`) chỉ cho biết runtime local đã nạp hay chưa, không cho biết upstream LLM còn trả lời không (sai key, hết quota, endpoint chết, OAuth account cần đăng nhập lại).
- Các ô chọn provider trên Admin Web (Template binding, Subagent, Background defaults, Background agent) liệt kê mọi provider, kể cả provider đã chết.
- Không có số liệu token đã dùng:
  - `LlmEvent` (`providers/llm/mod.rs:206`) chỉ có `Activity | TextDelta | ToolCall | Finished`. Không có usage.
  - Không wire nào (`gateway/wire_{openai,anthropic,gemini,codex}.rs`, adapter OpenAI-compatible) đọc usage từ upstream.
  - `task_flow/agent_settings/gateway_executor.rs:344` trả `usage: None`. Vì vậy `input_tokens`/`output_tokens` trong projections của task flow hiện luôn rỗng.

## 2. Ba module mới

| Module | Interface (nhỏ) | Giấu bên trong |
|---|---|---|
| **Provider Health** (`services/provider/health/`) | `snapshot()`, `check_now(ref)`, `observe(ref, signal)` | lịch probe, probe theo loại provider, ngưỡng chuyển trạng thái, chống dao động, timeout, giới hạn đồng thời |
| **Metered LLM** (`providers/llm/metered.rs`) | không có interface mới. Nó *là* một `LlmProvider` | đọc stream, tách `Usage`, phân loại lỗi, báo cho Health và Ledger |
| **LLM Usage Ledger** (`services/llm_usage/` + `database/llm_usage/`) | `record(entry)`, `query(filter) -> UsageReport` | gom theo giờ trong RAM, flush định kỳ, UPSERT, retention |

Web có thêm hai module: composable `useProviderHealth()` và component `ProviderSelect.vue`.

```
 Voice / Job / Wiki chat / Diagnostic          (metered at materialization)
                │  Arc<dyn LlmProvider>
                ▼
        ┌──────────────┐  observe(ref, Ok|Err)   ┌─────────────────┐
        │ Metered LLM  │ ───────────────────────▶│ Provider Health │◀── probe loop (60s)
        │  (decorator) │                          │  watch snapshot │
        └──────┬───────┘                          └────────┬────────┘
               │ record(usage)                             │ snapshot
               ▼                                           ▼
        ┌──────────────┐  flush 30s   SQLite      Admin API + System Live
        │ Usage Ledger │ ───────────▶ llm_usage_hourly      │
        └──────────────┘                                    ▼
                                         useProviderHealth() → ProviderSelect.vue
```

Điểm chính: **chỉ có một seam ở nơi materialize LLM** (Provider Catalog / Provider Runtime Manager bọc `Arc<dyn LlmProvider>` bằng `MeteredLlm`). Voice session, wiki chat, memory và diagnostic nhận metering tại seam đó; các call site chính gán `UsageSource` để phân tích nguồn gọi. Task-flow gateway executor là ngoại lệ vì dùng kiểu `LlmGatewayProvider` cụ thể, nên tự ghi usage cho Orchestrator Job. Thử bỏ `MeteredLlm`: ghi usage và báo health sẽ phải lặp lại ở các call site dùng `dyn LlmProvider`.

## 3. Provider Health

### 3.1 Mô hình trạng thái

```rust
pub enum HealthStatus { Up, Degraded, Down, Unknown }

pub enum HealthReason {            // mã ổn định, gửi lên UI
    Ok,
    Disabled,                      // provider.enabled = 0 → không probe
    Unauthorized,                  // 401/403, OAuth NeedsReauth
    RateLimited,                   // 429, pool cooling down
    Unreachable,                   // DNS/connect/TLS
    Timeout,
    UpstreamError,                 // 5xx, Transient
    RuntimeFailed,                 // RuntimeState::Failed | Quarantined (local)
    RuntimeNotLoaded,              // Cold, chưa prepare (local) — không coi là chết
    ProbeUnsupported,              // adapter chưa có probe
}

pub struct HealthEntry {
    pub provider: ProviderRef,     // origin + kind + key (config_catalog.rs)
    pub status: HealthStatus,
    pub reason: HealthReason,
    pub checked_at: Option<SystemTime>,
    pub latency_ms: Option<u32>,
    pub consecutive_failures: u8,
    pub source: HealthSource,      // Probe | Traffic | Manual
    pub detail: Option<String>,    // ≤ 200 ký tự, đã lọc secret
}
```

Quy tắc chuyển trạng thái nằm trong module. Caller không cần biết:

- `Unauthorized` → `Down` ngay. Gửi lại không tự khỏi.
- `RateLimited` → `Degraded`, không `Down`. Provider vẫn sống, chỉ đang bị giới hạn.
- `Unreachable | Timeout | UpstreamError` → `Degraded` ở lần 1, `Down` khi `consecutive_failures >= 2`. Mục đích là chống dao động.
- Một thành công bất kỳ, từ probe hoặc traffic thật → `Up`, reset bộ đếm.
- `LlmError::Rejected`, `UnsupportedCapability`, `ToolOutcomeUnknown` **không phải tín hiệu health**. Đó là lỗi request hoặc lỗi model. Đây là cùng nguyên tắc phân loại với ADR 0097: lỗi tạm thời của host không đầu độc trạng thái.
- Lỗi do huỷ (barge-in, job cancel) bị bỏ qua.

### 3.2 Interface

```rust
pub struct ProviderHealth { /* Arc<inner> */ }

impl ProviderHealth {
    /// Giá trị mới nhất; subscriber chậm chỉ thấy giá trị cuối (giống ADR 0146).
    pub fn snapshot(&self) -> watch::Receiver<Arc<HealthSnapshot>>;
    /// Nút "Ping" trên UI. Bounded timeout 10s, single-flight theo provider.
    pub async fn check_now(&self, provider: &ProviderRef) -> HealthEntry;
    /// Tín hiệu thụ động từ traffic thật; không await, không chặn hot path.
    pub fn observe(&self, provider: &ProviderRef, signal: HealthSignal);
}
```

`HealthSnapshot` = `BTreeMap<String /*public_key*/, HealthEntry>` + `generated_at`.

### 3.3 Probe: internal seam, theo adapter

Probe không được tốn token và không được materialize model local (ADR 0071: runtime manager bị giới hạn bộ nhớ). Mỗi Provider Adapter Registration (ADR 0147) khai thêm một mục tuỳ chọn:

```rust
pub enum HealthProbe {
    /// Gọi endpoint rẻ, không sinh token, từ typed config + credential đã resolve.
    Remote(fn(&TypedConfig, &ResolvedCredential, &reqwest::Client) -> ProbeFuture),
    /// Chỉ đọc RuntimeState từ Provider Runtime Manager (VAD/ASR/TTS/Speaker local).
    LocalRuntime,
    None,
}
```

| Adapter | Probe | Tốn token |
|---|---|---|
| `openai` (OpenAI-compatible) | `GET {base_url}/models` có Bearer. Thành công khi 2xx. Nếu có danh sách thì kiểm cả model đã cấu hình. | 0 |
| `llm_gateway` (anthropic/codex/gemini/copilot/muse) | Kiểm pool trong RAM: có account nào lease được không (không `NeedsReauth`, không cooling down). Không gọi mạng. Chi tiết: `services/llm_gateway`. | 0 |
| `opencode_free` | `GET` models/endpoint tương đương | 0 |
| Remote TTS Service | `GET /health` của service | 0 |
| VAD/ASR/TTS/Speaker local | `LocalRuntime`: `Ready → Up`, `Failed/Quarantined → Down`, `Cold/Queued/Loading → Unknown(RuntimeNotLoaded)` | 0 |

Không dùng chat completion 1 token làm probe mặc định. Lý do: nó tốn tiền, có thể chạm rate limit, và gây nhiễu cho thống kê usage. Nếu cần thì sau này thêm cờ opt-in theo từng provider.

### 3.4 Lịch probe

Chu kỳ phụ thuộc vào việc provider có đang được dùng hay không. Provider không ai dùng thì không probe theo lịch.

| Nhóm provider | Cách xác định | Probe nền |
|---|---|---|
| **Đang dùng** | Được bind bởi Template / Agent / Background default / Subagent, hoặc có traffic trong 24h | mỗi **5 phút** |
| **Đang dùng, đang `Down`** | như trên + `Down` | backoff 1 → 2 → 4 → 5 phút (để thấy hồi phục sớm), trần 5 phút |
| **Không dùng** | enabled nhưng không bind, không có traffic 24h | **không probe theo lịch**; chỉ probe *lazy* (dưới đây) |
| **Disabled** | `enabled = 0` | không bao giờ |

- **Probe lazy cho provider không dùng**: khi có người xem (subscriber của System Live hoặc mở `ProviderSelect` / trang Providers) và entry cũ hơn **15 phút**, probe một lần. Không ai xem thì không tốn gì, giống nguyên tắc chỉ-khi-có-subscriber của ADR 0146.
- **Traffic thay probe**: nếu traffic thật đã báo trạng thái trong chu kỳ hiện tại, bỏ qua lần probe đó. Provider bận rộn gần như không bị probe.
- Thêm jitter ±20% để các probe không dồn vào cùng một giây.
- Ba con số `used_interval = 5m`, `stale_after = 15m`, `usage_window = 24h` để trong config `[provider_health]`, có giá trị mặc định.
- Ước tính: 10 provider đang dùng, không traffic → 120 request `/models` mỗi giờ, đều không tốn token.
- Tối đa 4 probe đồng thời, mỗi probe timeout 5s. Probe không retry (giữ tinh thần ADR 0023).
- Health chỉ nằm trong RAM. Sau khi khởi động lại, mọi entry là `Unknown` và vòng probe đầu tiên chạy ngay. Health là quan sát tạm thời, không phải trạng thái bền, cùng lý do với ADR 0146.

### 3.5 Health là quan sát, không phải quyền quyết định

- Voice Session và Job **không** từ chối provider vì health `Down`. Health có thể sai (probe `/models` qua được nhưng chat lỗi, hoặc ngược lại). Admission chỉ dựa trên config và runtime như hiện nay.
- Lọc chỉ diễn ra ở UI khi chọn, và người dùng xem lại được (mục 5.2).
- Không có failover tự động giữa các provider trong thiết kế này. Muốn có thì cần ADR riêng.

## 4. Metered LLM và LLM Usage Ledger

### 4.1 Mở rộng `LlmEvent`

```rust
pub enum LlmEvent {
    Activity,
    TextDelta(String),
    ToolCall(ToolCall),
    Usage(TokenUsage),   // mới: tối đa một lần, ngay trước Finished
    Finished,
}

pub struct TokenUsage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cached_input_tokens: Option<u64>,
    pub reasoning_tokens: Option<u64>,
}
```

Trường hợp không có `Usage` nghĩa là **không biết**, không phải 0 (giữ đúng ADR 0102). Mỗi wire tự lấy usage từ upstream:

| Wire | Nguồn usage |
|---|---|
| OpenAI-compatible adapter | Dùng OpenAI Responses API; đọc `response.completed.response.usage`, gồm input/output và cached/reasoning details nếu có. |
| Gateway `wire_openai` | Gửi `stream_options: {include_usage: true}`. Chunk cuối có `usage.prompt_tokens/completion_tokens`. Server không hỗ trợ trường này thì bỏ qua (unknown). |
| `wire_anthropic` | `message_start.message.usage.input_tokens` + `message_delta.usage.output_tokens` (+ `cache_read_input_tokens`) |
| `wire_gemini` | `usageMetadata.promptTokenCount/candidatesTokenCount` ở chunk cuối |
| `wire_codex` | `response.completed.response.usage` |

Các consumer hiện có phải bỏ qua `LlmEvent::Usage`: `collect_chat_stream`, các vòng lặp ở voice actor và delivery. Đây là thay đổi cơ học, trình biên dịch sẽ chỉ ra mọi chỗ vì `match` phải đầy đủ.

### 4.2 `MeteredLlm`: decorator tại seam materialize

```rust
pub(crate) struct MeteredLlm {
    inner: Arc<dyn LlmProvider>,
    provider: ProviderRef,
    provider_id: Option<i64>,
    model: Arc<str>,
    deps: MeteringDeps, // Ledger + observer Health tuỳ lifecycle
}
// impl LlmProvider: ủy quyền mọi method; stream()/invoke() bọc stream để
// - gặp LlmEvent::Usage → ledger.record(...)
// - kết thúc Ok           → ledger.record(Success) + observer.observe(Success)
// - Err(e)                → ledger.record(Failed) + observer.observe(classify(e)) nếu có
```

- Bọc **một lần** ở nơi Provider Catalog hoặc Provider Runtime Manager trả ra LLM runtime. Diagnostic cũng đi qua đây. Nhờ vậy nút "Test LLM" đồng thời cập nhật health (`source: Manual`).
- `agent_task()` và `durable_media()` được ủy quyền nguyên vẹn. Usage của Muse agent session nằm ngoài phạm vi v1, sẽ đo nếu upstream có báo.
- `gateway_executor.rs` đọc `LlmEvent::Usage` để điền `ModelResponse.usage` và tự ghi Ledger vì executor gọi `LlmGatewayProvider` cụ thể. Executor này chỉ phục vụ Orchestrator Job. WikiChat Admin Ask chạy qua `LlmRuntime` đã bọc `MeteredLlm` và gán `UsageSource::WikiChat`.

**Nguồn sử dụng (source attribution).** Decorator không biết ai đang gọi. Vì vậy thêm một field vào `LlmRequest`:

```rust
pub enum UsageSource { Voice, Job, WikiChat, Memory, Diagnostic, Other }
pub struct LlmRequest { /* ... */ pub usage_source: UsageSource /* default Other */ }
```

Call site nào chưa gán thì rơi vào `Other`. Mặc định này không làm vỡ code.

### 4.3 Ledger: gom trong RAM, flush theo lô

Mỗi lời gọi không ghi SQLite ngay. Lý do là tránh tranh chấp ghi (ADR 0064) trên hot path của voice.

```rust
impl LlmUsageLedger {
    pub fn record(&self, entry: UsageEntry);               // O(1), không await
    pub async fn query(&self, filter: UsageFilter) -> Result<UsageReport, DbError>;
}
```

- Trong RAM: `HashMap<BucketKey, Counters>` với `BucketKey = (provider_public_key, model, source, hour_start)`.
- Task flush chạy mỗi 30s và khi tắt máy êm (ADR 0028). Một transaction UPSERT cộng dồn tất cả. Nếu crash thì mất tối đa 30s số liệu. Mức này chấp nhận được vì đây là telemetry, không phải billing.
- `query` cộng thêm phần trong RAM chưa flush, nên UI thấy số gần thời gian thực.

Migration (`crates/vela-server/migrations/0145_llm_usage_hourly.sql`, forward-only):

```sql
CREATE TABLE llm_usage_hourly (
  provider_key        TEXT    NOT NULL,   -- ProviderRef::public_key(): "key" hoặc "config:llm:key"
  provider_id         INTEGER,            -- NULL cho Config Provider; không FK → xoá provider không bị chặn (ADR 0070)
  model               TEXT    NOT NULL,
  source              TEXT    NOT NULL,   -- voice|job|wiki_chat|memory|diagnostic|other
  hour_start          INTEGER NOT NULL,   -- unix seconds, UTC
  requests            INTEGER NOT NULL DEFAULT 0,
  failed_requests     INTEGER NOT NULL DEFAULT 0,
  usage_unknown       INTEGER NOT NULL DEFAULT 0,  -- request thành công nhưng không có Usage
  input_tokens        INTEGER NOT NULL DEFAULT 0,
  output_tokens       INTEGER NOT NULL DEFAULT 0,
  cached_input_tokens INTEGER NOT NULL DEFAULT 0,
  reasoning_tokens    INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (provider_key, model, source, hour_start)
) WITHOUT ROWID;
CREATE INDEX llm_usage_hourly_hour ON llm_usage_hourly(hour_start);
```

Retention: xoá các hàng cũ hơn 180 ngày trong job dọn dẹp hiện có. SQL nằm trong `database/llm_usage/mod.rs` theo pattern domain module. Không có SQL nào ở service hay route.

Bảng chỉ có metadata: không lưu prompt, output hay secret (ADR 0024 privacy-by-default).

## 5. Admin API và Admin Web

### 5.1 API

| Route | Mục đích |
|---|---|
| `GET /api/admin/providers` | Mỗi item có thêm `health: HealthEntry \| null` (additive, không đổi field cũ). Query mới: `health=up,degraded` để lọc phía server. |
| `GET /api/admin/providers/health` | Toàn bộ `HealthSnapshot` (cho script và System MCP) |
| `POST /api/admin/providers/{key}/health/check` | `check_now`. Trả về `HealthEntry`. |
| `GET /api/admin/providers/{key}/usage?range=24h\|7d\|30d&bucket=hour\|day` | `{totals, series[], by_model[], by_source[]}` |
| `GET /api/admin/llm-usage?range=…` | Tổng theo từng LLM provider (cho trang tổng quan) |
| `GET /api/admin/system/live` | Thêm phần `provider_health` (additive, vẫn `v: 1`; client cũ bỏ qua field lạ) |

Có thể chọn SSE riêng cho health. Thiết kế này tái dùng System Live để không tốn thêm kết nối HTTP/1.1, xem phần Consequences của ADR 0146.

### 5.2 Web

**`useProviderHealth()`**, theo mẫu `useSystemLive()`. Một nguồn duy nhất cho trạng thái health: đọc từ stream System Live, nếu không có thì đọc từ `GET /providers/health`. Trả về `healthOf(key)`, `isSelectable(key)` và `checkNow(key)`.

**`ProviderSelect.vue`** thay các `<select class="admin-input">` đang nằm rải rác:

- `components/templates/TemplateFormDialog.vue:227`. `TemplateConfigurationPanel.vue` và `pages/templates/TemplateDetailPage.vue` hiện không chứa select provider.
- `pages/background/SubagentCreateModal.vue:292`
- `pages/background/BackgroundProvidersPage.vue:211,278,312`
- `pages/background/BackgroundAgentDetailPage.vue:794,1113`

```ts
defineProps<{
  kind: 'llm' | 'tts' | 'asr' | 'vad' | 'speaker'
  modelValue: string | number | null
  options: ProviderOption[]           // caller vẫn quyết định ứng viên (capability, origin…)
  valueKey?: 'id' | 'ref'             // template dùng id, background dùng provider_ref
}>()
```

Hành vi do component này quản lý, caller không cần biết:

1. Mặc định ẩn provider `Down` và `disabled`.
2. Provider `Degraded` hoặc `Unknown` vẫn hiện, kèm chấm vàng hoặc xám. Không ẩn `Unknown` vì ngay sau khi khởi động mọi provider đều `Unknown`.
3. **Giá trị đang chọn luôn được hiện**, kể cả khi nó `Down`, kèm cảnh báo đỏ "Provider đang không hoạt động". Nếu không, form sẽ âm thầm xoá binding.
4. Có công tắc "Hiện cả provider không hoạt động" cho trường hợp cần cấu hình trước.
5. Có tooltip hiện `reason`, `checked_at` và `latency_ms`.

Gom về một component cho locality: quy tắc lọc sửa một chỗ thì đúng ở cả bảy select provider thực tế trong các trang được chỉ ra.

**Trang Providers** (`views/ProvidersView.vue`, `ProviderCatalogCard.vue`):

- Badge health trên mỗi card (Up/Degraded/Down/Unknown), kèm thời gian kiểm tra gần nhất.
- Nút "Ping" gọi `checkNow`.
- Card LLM có dòng "24h: 1.2M tokens · 340 req".

**Trang Provider detail** (`pages/providers/ProviderDetailPage.vue`) có tab mới **Usage** cho LLM:

- 4 KPI: Requests, Input tokens, Output tokens, tỉ lệ `usage_unknown`. Tỉ lệ này cho admin biết provider nào không báo usage.
- Biểu đồ cột xếp chồng input/output theo giờ hoặc ngày. Bảng phân tách theo `model` và `source`.
- Chọn range 24h/7d/30d.

## 6. Kiểm thử (qua interface)

- **Provider Health**: dùng fake clock và fake probe (adapter thứ hai ở internal seam). Kiểm bảng chuyển trạng thái: 1 lỗi → Degraded, 2 lỗi → Down, 1 thành công → Up, 429 → Degraded, 401 → Down, `Rejected` không đổi trạng thái, traffic gần đây thì bỏ qua probe.
- **MeteredLlm**: bọc một `LlmProvider` giả phát stream có hoặc không có `Usage`, có hoặc không có lỗi. Assert các lời gọi tới fake Health và fake Ledger.
- **Wire parsers**: fixture SSE thật của từng vendor, kèm `usage`, trong `gateway/tests.rs` và `openai/tests.rs`.
- **Ledger**: dùng SQLite in-memory. Hai lần flush cùng bucket thì cộng dồn. `query` phải gồm cả phần chưa flush.
- **Admin API**: `tests/admin_api.rs` kiểm field `health` và route usage.
- **Web**: `ProviderSelect.test.ts` cho 5 hành vi ở 5.2. Chạy test bằng `scripts/agent-test.sh`.

## 7. Thứ tự triển khai (issue trong `.scratch/provider-health-llm-usage/`)

1. `LlmEvent::Usage` + `TokenUsage`. Các consumer bỏ qua nó. Mỗi wire parse usage, có fixture test.
2. `gateway_executor` điền `ModelResponse.usage`. Task flow có số thật.
3. `LlmUsageLedger` + migration + `database/llm_usage`.
4. `MeteredLlm` bọc tại seam materialize. Thêm `UsageSource` vào `LlmRequest` và gán ở các call site chính.
5. `ProviderHealth`: state machine, probe registration, vòng lặp nền, `observe` từ `MeteredLlm`.
6. Admin API: field `health`, health routes, usage routes, phần `provider_health` trong System Live.
7. Web: `useProviderHealth`, `ProviderSelect` thay các select provider thực tế, badge và Ping, tab Usage.

Bước 1–4 (usage) và bước 5 (health) độc lập với nhau cho tới bước 6.

## 8. Quyết định cho các câu hỏi mở

- OpenAI-compatible provider không có `/models` nhận `ProbeUnsupported` và được cập nhật từ traffic; không gửi chat completion một token làm probe.
- Lưu binding tới provider `Down` chỉ hiện cảnh báo ở UI. Server không trả 409 vì health.
- Ước tính chi phí để ngoài v1; bảng giá thay đổi theo vendor/model.
- Usage gateway không tách theo OAuth account trong v1; bucket giữ Provider, model và source.

## 9. Thuật ngữ cần thêm vào CONTEXT.md

- **Provider Health**: trạng thái quan sát gần nhất (Up/Degraded/Down/Unknown) của một Provider Instance, chỉ nằm trong RAM. Nó không phải quyền admission. _Avoid_: provider status, readiness.
- **Health Probe**: phép kiểm rẻ, không sinh token, do Provider Adapter Registration khai, chạy định kỳ. _Avoid_: ping chat, smoke test.
- **LLM Usage Ledger**: bảng tổng hợp token theo giờ × provider × model × source. Usage vắng mặt nghĩa là không biết, không phải 0. _Avoid_: billing, cost log.

## 10. Kết quả triển khai và các khác biệt

- OpenAI-compatible adapter trong checkout dùng OpenAI Responses API. Adapter đọc `response.completed.response.usage` và không gửi `stream_options.include_usage`, vì option đó thuộc Chat Completions; gateway `wire_openai` vẫn gửi option này.
- Danh sách ban đầu có nêu `TemplateConfigurationPanel.vue` và `TemplateDetailPage.vue`, nhưng hai view này không sở hữu provider select. Thay bảy select có thật tại Template form, Subagent modal, Background providers và Background agent detail.
- Gateway custom executor chỉ tạo Orchestrator Job nên ghi `UsageSource::Job`. WikiChat Admin Ask đi qua `MeteredLlm` và gán `UsageSource::WikiChat`.
- Admin API bổ sung health/usage và ghép `provider_health` vào System Live `v:1`. Usage aggregate endpoint có provider totals kể cả phần ledger chưa flush.
- OpenCode Free và ChillAudio dùng HTTP probe implementation chung. Gate cục bộ bao gồm fake HTTP/local runtime/gateway pool; không gọi live upstream OpenCode/ChillAudio, không dùng credential thật và không chạy browser/manual acceptance.
- Các gate đã chạy theo từng ticket gồm wire/ledger/health/API/web focused tests, web typecheck và full web suite. `scripts/agent-test.sh full` đã PASS (workspace, 1207s) với `CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=0`. Qualification-provider suite cũng PASS qua wrapper (1280s) sau khi serialize build bằng `CARGO_BUILD_JOBS=1`; library target báo 934 passed, 10 ignored, 0 failed. Các lần chạy trước đó gặp lỗi artifact/ENOSPC, không phải test failure; chi tiết nằm trong ticket 10. Live upstream OpenCode/ChillAudio và browser/manual acceptance chưa chạy.
