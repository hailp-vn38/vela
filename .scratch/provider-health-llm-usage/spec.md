# Provider Health và LLM Usage Ledger

Status: resolved

Nguồn: thiết kế [docs/adr/0184-provider-runtime-memory-and-health.md](../../docs/adr/0184-provider-runtime-memory-and-health.md) (2026-11-17). Spec này chốt phạm vi, interface và ranh giới ticket; thiết kế chi tiết (bảng probe, migration, hành vi `ProviderSelect`) nằm trong tài liệu đó.

Từ vựng: [CONTEXT.md](../../CONTEXT.md) (Provider Instance, Provider Origin, Provider Reference, Provider Configuration Catalog, Provider Adapter Registration, Provider Runtime Manager, Provider Diagnostic, LLM Operation). Liên quan: ADR 0023 (zero retries), ADR 0064 (SQLite contention), ADR 0071 (runtime manager), ADR 0097 (phân loại lỗi), ADR 0102 (usage vắng = không biết), ADR 0130 (LLM gateway), ADR 0146 (System Live), ADR 0147 (registration).

Đường dẫn tính từ `crates/vela-server/src/`. Số dòng đúng tại ngày lập (2026-11-17).

## Problem Statement

1. **Không biết provider còn sống.** Chỉ có Provider Diagnostic thủ công (`app/admin/providers/diagnostics.rs`). `RuntimeState` (`services/provider/runtime/status.rs`) chỉ phản ánh runtime local, không phản ánh upstream LLM: key sai, hết quota, endpoint chết, OAuth account cần đăng nhập lại đều không hiển thị cho tới khi Voice Session hoặc Job thất bại.
2. **Ô chọn provider không lọc.** 8 `<select>` trong Admin Web liệt kê mọi provider, kể cả provider đã chết.
3. **Không có số liệu token.**
   - `LlmEvent` (`providers/llm/mod.rs:206`) không có usage.
   - Không wire nào đọc usage từ upstream.
   - `services/task_flow/agent_settings/gateway_executor.rs:344` trả `usage: None`, nên `input_tokens`/`output_tokens` trong `services/task_flow/projections.rs` luôn bằng 0.

## Solution

Ba module phía server, hai module phía web:

| Module | Interface | Vị trí |
|---|---|---|
| Provider Health | `snapshot()`, `check_now(ref)`, `observe(ref, signal)` | `services/provider/health/` |
| Metered LLM | là một `LlmProvider` (decorator), không thêm method | `providers/llm/metered.rs` |
| LLM Usage Ledger | `record(entry)`, `query(filter)` | `services/llm_usage/`, SQL ở `database/llm_usage/` |
| `useProviderHealth()` | `healthOf`, `isSelectable`, `checkNow` | `apps/admin-web/src/composables/` |
| `ProviderSelect.vue` | `kind`, `modelValue`, `options`, `valueKey` | `apps/admin-web/src/components/providers/` |

Health là **quan sát, không phải quyền admission**: Voice Session và Job không từ chối provider vì `Down`. Lọc chỉ diễn ra ở UI.

## User Stories

1. As a admin, I want thấy trạng thái Up/Degraded/Down/Unknown của từng provider trên trang Providers, so that tôi biết provider nào hỏng trước khi người dùng gặp lỗi.
2. As a admin, I want nút Ping cho từng provider, so that tôi kiểm tra ngay sau khi sửa key hoặc đăng nhập lại account.
3. As a admin, I want ô chọn provider ẩn provider `Down` nhưng vẫn hiện provider đang được chọn kèm cảnh báo, so that tôi không chọn nhầm provider chết và không mất binding âm thầm.
4. As a admin, I want xem token input/output theo giờ/ngày, theo model và nguồn gọi cho từng LLM provider, so that tôi biết provider nào tiêu nhiều.
5. As a admin, I want thấy tỉ lệ request không có usage, so that tôi biết provider nào không báo token.
6. As a người vận hành, I want provider không dùng tới không bị ping theo lịch, so that không tốn request vô ích và không chạm rate limit.
7. As a nhà phát triển, I want call site LLM không phải sửa để có usage và health, so that thêm call site mới không quên đo.
8. As a nhà phát triển provider, I want khai probe trong Provider Adapter Registration, so that provider mới tự có health.

## Implementation Decisions

### LLM usage

- Thêm `LlmEvent::Usage(TokenUsage)`, phát tối đa một lần, ngay trước `Finished`. `TokenUsage { input_tokens, output_tokens, cached_input_tokens: Option, reasoning_tokens: Option }`. Không có event `Usage` nghĩa là không biết, không phải 0.
- Mọi consumer hiện có (`collect_chat_stream`, voice actor, delivery, diagnostic runners) bỏ qua `Usage`.
- Nguồn usage theo wire: OpenAI-compatible gửi `stream_options.include_usage`; Anthropic dùng `message_start` + `message_delta`; Gemini dùng `usageMetadata`; Codex dùng `response.completed.response.usage`.
- `LlmRequest` (`providers/llm/mod.rs:248`) thêm `usage_source: UsageSource`, mặc định `Other`. `UsageSource = Voice | Job | WikiChat | Memory | Diagnostic | Other`.

### Metered LLM: seam

- `MeteredLlm` bọc `Arc<dyn LlmProvider>` ngay sau `LlmFactory::build` ở hai nơi: `providers/loader.rs:201` (legacy/config) và `providers/database_loader.rs:433` (database). Cả hai gọi chung một helper `meter_llm(provider, ProviderRef, model, &deps)` để không lặp.
- Decorator ủy quyền mọi method. `stream()`/`invoke()` bọc stream: gặp `Usage` thì `ledger.record`; kết thúc OK thì `health.observe(Success)`; lỗi thì `health.observe(Failure(classify(e)))` và `ledger.record_failed`.
- `agent_task()`, `durable_media()` ủy quyền nguyên vẹn. Không đo usage Muse agent session trong v1.
- **Ngoại lệ đã biết:** task flow dùng thẳng `LlmGatewayProvider` (kiểu cụ thể, `gateway_executor.rs:32`), không qua `dyn LlmProvider`. `gateway_executor` tự gọi `ledger.record` và `health.observe` sau mỗi round, với `UsageSource::Job` hoặc `WikiChat`.

### LLM Usage Ledger

- `record()` là O(1), không await: cộng vào `HashMap<(provider_key, model, source, hour_start), Counters>` trong RAM.
- Flush mỗi 30s và khi graceful shutdown (ADR 0028), trong một transaction UPSERT cộng dồn. Crash thì mất tối đa 30s. Chấp nhận được vì đây là telemetry.
- `query()` cộng thêm phần chưa flush.
- Migration `0145_llm_usage_hourly.sql`, schema theo tài liệu thiết kế §4.3. Không FK tới `providers`, để ADR 0070 conditional delete không bị chặn.
- Retention 180 ngày, chạy trong job dọn dẹp hiện có.
- Chỉ metadata. Không prompt, output, secret.

### Provider Health

- Trạng thái `Up | Degraded | Down | Unknown` + `HealthReason` (bảng §3.1 tài liệu thiết kế). Chỉ trong RAM; sau restart mọi entry là `Unknown`.
- Quy tắc chuyển:

  | Tín hiệu | Kết quả |
  |---|---|
  | `Unauthorized` | `Down` ngay |
  | `RateLimited` | `Degraded` |
  | `Unreachable`, `Timeout`, `UpstreamError` | `Degraded` ở lần 1, `Down` khi `consecutive_failures >= 2` |
  | Bất kỳ thành công nào | `Up` |
  | `Rejected`, `UnsupportedCapability`, `ToolOutcomeUnknown`, huỷ | bỏ qua |

- Phát snapshot bằng `tokio::sync::watch`, giống ADR 0146.
- `check_now`: timeout 10s, single-flight theo provider.

### Probe

- `ProviderAdapterRegistration` (ADR 0147) có thêm `health_probe: HealthProbe = Remote(fn) | LocalRuntime | None`. Probe không sinh token và không materialize model local.

  | Adapter | Probe |
  |---|---|
  | `openai` | `GET {base_url}/models`, kiểm cả model đã cấu hình nếu có danh sách |
  | `llm_gateway` | kiểm pool trong RAM: có account lease được không. Không gọi mạng |
  | `opencode_free` | `GET` endpoint models |
  | Remote TTS | `GET /health` |
  | Local VAD/ASR/TTS/Speaker | đọc `RuntimeState`: `Ready` → Up; `Failed`/`Quarantined` → Down; `Cold`/`Queued`/`Loading` → Unknown |

- Adapter không có probe → `Unknown(ProbeUnsupported)`, chỉ cập nhật qua traffic.

### Lịch probe

| Nhóm | Ping nền |
|---|---|
| Đang dùng (bind bởi Template/Agent/Background default/Subagent, hoặc có traffic trong 24h) | 5 phút |
| Đang dùng và `Down` | backoff 1 → 2 → 4 → 5 phút |
| Không dùng | không theo lịch. Probe lazy khi có người xem và entry cũ hơn 15 phút |
| Disabled | không bao giờ |

- Traffic thật trong chu kỳ hiện tại thì bỏ qua lần probe đó.
- Jitter ±20%. Tối đa 4 probe đồng thời, timeout 5s, không retry.
- Config `[provider_health]`: `used_interval = "5m"`, `stale_after = "15m"`, `usage_window = "24h"`, `enabled = true`.

### Admin API (additive)

- `GET /api/admin/providers`: mỗi item thêm `health: HealthEntry | null`. Query mới: `health=up,degraded`.
- `GET /api/admin/providers/health`
- `POST /api/admin/providers/{key}/health/check`
- `GET /api/admin/providers/{key}/usage?range=24h|7d|30d&bucket=hour|day`
- `GET /api/admin/llm-usage?range=…`
- `GET /api/admin/system/live`: thêm `provider_health`, vẫn `v: 1`. Khi có subscriber, server coi các provider như "đang được xem" để kích hoạt probe lazy.

### Admin Web

- `useProviderHealth()` đọc từ `useSystemLive()`. Nếu không có thì đọc `GET /providers/health`.
- `ProviderSelect.vue` thay 8 select:
  - `components/templates/TemplateFormDialog.vue:227`, `TemplateConfigurationPanel.vue`, `pages/templates/TemplateDetailPage.vue`
  - `pages/background/SubagentCreateModal.vue:292`
  - `pages/background/BackgroundProvidersPage.vue:211,278,312`
  - `pages/background/BackgroundAgentDetailPage.vue:794,1113`
- Hành vi `ProviderSelect`, theo tài liệu thiết kế §5.2:
  - ẩn `Down` và disabled;
  - `Degraded`/`Unknown` vẫn hiện, kèm chấm màu;
  - giá trị đang chọn luôn hiện, kèm cảnh báo;
  - có công tắc "hiện cả provider không hoạt động";
  - tooltip hiện reason, checked_at, latency.
- Trang Providers: badge health, nút Ping, dòng "24h tokens" cho LLM.
- Provider detail có tab Usage gồm KPI, biểu đồ input/output theo thời gian, bảng theo model và source.

### Quyết định mặc định cho câu hỏi mở

| Câu hỏi | Mặc định | Có thể đổi khi triage |
|---|---|---|
| OpenAI-compatible không có `/models` | `ProbeUnsupported`, chỉ dựa traffic. Không probe chat 1 token | thêm cờ opt-in theo provider |
| Lưu binding tới provider `Down` | chỉ cảnh báo ở UI, server không chặn | 409 + `force` |
| Ước tính chi phí ($) | ngoài phạm vi | v2 |
| Usage theo account OAuth trong pool | ngoài phạm vi | thêm `account_label` vào bucket |

### Phương án đã cân nhắc và loại

- **Probe bằng chat completion 1 token:** loại. Tốn tiền, chạm rate limit, làm nhiễu usage.
- **Ghi usage từng request vào `job_events` hoặc một bảng per-request:** loại. Ghi SQLite trên hot path voice (ADR 0064). ADR 0102 cũng đã loại bảng `job_llm_calls` riêng.
- **Mỗi call site tự ghi usage:** loại. Có 5+ call site, dễ quên. Decorator tại seam materialize cho locality.
- **Lưu health vào SQLite:** loại. Health là quan sát tạm thời, lý do giống ADR 0146.
- **SSE riêng cho health:** loại. Tốn thêm một kết nối HTTP/1.1 mỗi tab. Gộp vào System Live.
- **Failover tự động khi provider `Down`:** ngoài phạm vi. Cần ADR riêng.

## Testing Decisions

- Test đi qua interface của module, không đi qua bên trong.
- **Wire parsers:** fixture SSE thật có usage và không có usage, trong `providers/llm/openai/tests.rs` và `providers/llm/gateway/tests.rs`.
- **MeteredLlm:** dùng `LlmProvider` giả với stream có/không có `Usage`, OK hoặc lỗi từng loại. Assert lời gọi tới Health và Ledger giả.
- **Ledger:** SQLite in-memory. Hai lần flush cùng bucket thì cộng dồn. `query` gồm phần chưa flush. Shutdown phải flush. Retention xoá đúng.
- **Health:** dùng fake clock và fake probe. Kiểm bảng chuyển trạng thái, bảng lịch (đang dùng / không dùng / Down backoff / disabled), traffic bỏ qua probe, lazy probe khi có subscriber, single-flight `check_now`.
- **Admin API:** `tests/admin_api.rs` kiểm field `health`, các route health/usage, phần `provider_health` trong System Live.
- **Web:** `ProviderSelect.test.ts` cho 5 hành vi. `useProviderHealth.test.ts` cho cả nguồn stream và fallback REST.
- Chạy `scripts/agent-test.sh targeted <filter> vela-server` sau mỗi ticket. Ticket cuối chạy `scripts/agent-test.sh full`. Không chạy `cargo test` trực tiếp.

## Out of Scope

- Failover hoặc định tuyến tự động theo health.
- Server từ chối admission vì health.
- Chi phí ($), budget hay quota theo token.
- Usage của Muse agent session (`agent_task()`), embedding, vision.
- Health của External MCP server (đã có `test/connection` riêng).
- Đổi Provider Diagnostic hiện có, ngoài việc nó đi qua `MeteredLlm` nên cập nhật health.

## Tickets

| # | Ticket | Blocked by |
|---|---|---|
| 01 | [`LlmEvent::Usage` và usage cho adapter OpenAI-compatible](issues/01-llm-event-usage-openai.md) | — |
| 02 | [Usage cho các wire của LLM gateway và task flow](issues/02-gateway-wire-usage.md) | 01 |
| 03 | [LLM Usage Ledger: migration, domain module, flush](issues/03-usage-ledger.md) | — |
| 04 | [`MeteredLlm` và `UsageSource`](issues/04-metered-llm.md) | 01, 03 |
| 05 | [Provider Health: state machine và interface](issues/05-provider-health-core.md) | — |
| 06 | [Health probe và lịch probe](issues/06-health-probes-scheduler.md) | 04, 05 |
| 07 | [Admin API cho health và usage](issues/07-admin-api.md) | 03, 05 |
| 08 | [Web: `useProviderHealth` và `ProviderSelect`](issues/08-web-provider-select.md) | 07 |
| 09 | [Web: badge, Ping, tab Usage](issues/09-web-providers-health-usage.md) | 07 |
| 10 | [CONTEXT.md, ADR 0151/0152, test toàn bộ](issues/10-context-adr-full-test.md) | 02, 06, 08, 09 |

Hai nhánh song song tới ticket 07: usage (01 → 02, 01 + 03 → 04) và health (05 → 06).
