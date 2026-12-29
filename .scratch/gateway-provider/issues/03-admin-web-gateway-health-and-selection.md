# 03: Admin Web — health của Gateway Model, lý do option không dùng được, tags cho model ngoài preset

Status: resolved
Spec: ../spec.md (user stories 17–27)
Thiết kế: docs/adr/0185-llm-gateway-limits-and-usage.md, bước 1, 2, 3

Gộp ba bước vì cùng phục vụ việc chọn provider trên Admin Web. Phần Rust (`provider::health`, `admin::background`) là một vòng build `vela-server`; phần web là một vòng Vitest. Không đổi interface của gateway, làm song song với 01/02 được.

## Phạm vi

**Bước 1: probe health từ trạng thái lease.**
- Đưa Gateway Model vào catalog health. Hiện `catalog_snapshot` (`provider/health/scheduler.rs`, dùng cho cả `sync_catalog_now`) chỉ đọc bảng `providers` qua `Database::provider_health_catalog`, nên ref `gateway:` không bao giờ được probe và luôn hiện "Chưa rõ":
  - Thêm mỗi row `llm_gateway_models` thành `ProviderRef { origin: Gateway, kind: "llm", key }` với cờ `enabled` của row.
  - Đưa vào tập `active` khi row đang được dùng: binding Template nguồn `gateway` (`template_provider_bindings.gateway_model_ref`, Template/Agent bật), `server_provider_defaults` nguồn `gateway` (ADR 0171; ref có thể mang `@account`), hoặc `background_settings` trỏ tới. Có thể mở rộng truy vấn `provider_health_catalog` hoặc thêm một truy vấn riêng cho gateway.
- `ProductionProber::new` nhận `Arc<GatewayLeases>` (hai chỗ gọi trong `app/state.rs`; lấy từ `hub.leases()` hoặc `ProviderBuildContext.gateway`).
- Nhánh `ProviderOrigin::Gateway` đặt đầu `probe_provider`, trước `desired_provider`; bỏ các nhánh `Gateway` cũ không còn tới được (`desired_provider` trả `None`, `probe_local_runtime` trả `Unsupported`).
- Đọc row bằng `GatewayModels::get` (không `served`). Không có row → `Unsupported("provider_configuration_unavailable")`; row tắt → `Unsupported("provider_disabled")`; row bật → `GatewayLeases::probe(&model.binding())`:
  `Ok` → `Success { latency_ms: None, detail: Some("lease_available") }`; `CoolingDown` → `Failure { RateLimited }`; `NeedsReauth` → `Failure { Unauthorized }`; `Unavailable` → `Failure { Unreachable }`.
- Thay `gateway_failure_kind` (chỉ có khi test) bằng hàm map production `NoLease` → `HealthSignalKind`.
- Nếu ticket 02 đã đổi `NoLease::CoolingDown` thành struct variant thì match theo dạng mới.

**Bước 2: dropdown nói lý do.**
- `app/admin/background/settings.rs`: thêm row gateway đang tắt vào `llm_providers` với `"disabled": true`, chỉ ở JSON cho web. `resolve_llm_provider_catalog` và routing của `ServerModelGateway` giữ nguyên.
- Giữ lựa chọn đang lưu trong JSON. Hiện nó bị thay trước khi tới web, nên chỉ thêm row tắt vào `llm_providers` thì dropdown vẫn không thấy option đang chọn:
  - `valid_ref` (`settings.rs`) đổi ref không có trong catalog hoặc thiếu tag `chat` thành `DEFAULT_ORCHESTRATOR_PROVIDER_REF`.
  - `project_agents_json_with_skills` (`services/task_flow/agent_settings/resolution.rs`) bỏ ref không `in_catalog` (cả provider của agent lẫn `tool_providers`).
  - Đổi: hai projection này trả ref đang lưu khi nó là row gateway đang tắt, hoặc có trong catalog nhưng thiếu tag; ref không tồn tại vẫn rơi về mặc định như cũ. Chỉ projection cho web đổi; `resolve_effective_agents` và routing không đổi, nên row tắt vẫn không được gọi.
  - Kiểm tra web: lưu lại form mà không đổi gì thì ghi đúng ref đang lưu (không tự đổi sang mặc định, cũng không làm hỏng validate lúc lưu).
- `api/types/agent-jobs.ts`: `BackgroundProviderOption.disabled?: boolean`.
- `backgroundAgentUtils.ts`: `providerOptionsForAgent`/`providerOptionsForTag` giữ option đang chọn dù thiếu tag, kèm `missing_tags: string[]`.
- `ProviderSelect.vue`: hậu tố "đã tắt" / "thiếu tag `<tag>`"; khoá i18n en + vi trong `i18n/provider-select.ts`.
- `BackgroundAgentDetailPage.vue`: option đang chọn là gateway và bị tắt/thiếu tag thì hiện link sang `LlmGatewayModelEditorPage` của row đó. Các màn khác chỉ được nhãn mới.

**Bước 3: model ngoài preset.**
- `LlmGatewayModelEditorPage.vue`: `isPresetModel`; khi tạo và ngoài preset thì hiện cảnh báo dưới Capability Tags; `tagsConfirmed` thành `true` khi `toggleTag` hoặc tick ô xác nhận; khoá Lưu khi `isCreateMode && !isPresetModel && !tagsConfirmed`. Không đoán tag, không đổi chế độ sửa.

## Test

- `scheduler`: catalog có row gateway với đúng cờ `enabled`; row là server default nguồn `gateway` hoặc được Template bind thì nằm trong `active`.
- `production_tests.rs`: hàm map `NoLease` → outcome (hub không DB, `GatewayRecords` giả của `test-support`); nhánh đọc row (không có row, row tắt, row bật tới `probe`) bằng DB test theo mẫu `services/provider/diagnostic/gateway_tests.rs`.
- Rust test cho settings: row tắt có `disabled: true`; agent (và orchestrator/worker) đang chọn row tắt hoặc row thiếu tag thì JSON vẫn trả ref đó; ref không tồn tại rơi về mặc định; routing (`resolve_effective_agents`) với row tắt vẫn ra ref mặc định.
- Vitest: `backgroundAgentUtils` (option đang chọn thiếu tag vẫn còn, có `missing_tags`); `ProviderSelect.test.ts` (nhãn đã tắt, thiếu tag); `LlmGatewayModelEditorPage` (ngoài preset khoá Lưu tới khi chạm tags; preset lưu ngay).

```bash
scripts/agent-test.sh targeted provider::health vela-server
scripts/agent-test.sh targeted admin::background vela-server
scripts/agent-test.sh web test
scripts/agent-test.sh web typecheck
scripts/agent-test.sh check
```

## Tiêu chí xong

- [ ] Gateway Model có account `Active` hiện "● Hoạt động" trong `ProviderSelect` mà không cần call trước; account cần đăng nhập lại hiện `down` với reason `unauthorized`; row tắt hiện `provider_disabled`.
- [ ] Tắt một Gateway Model đang được agent dùng: dropdown hiện "tên model (model) · đã tắt" kèm link sửa. Bỏ tag `chat`: hiện "thiếu tag `chat`".
- [ ] Tạo model ngoài preset không lưu được khi chưa xác nhận tags.

## Comments

- Quyết định (người dùng xác nhận): `validation.rs` giữ `is_unchanged`. Ref không đổi so với lần lưu trước bỏ qua kiểm tra validate, kể cả ref còn trong catalog. Giữ để không chặn lưu lại cấu hình cũ.
