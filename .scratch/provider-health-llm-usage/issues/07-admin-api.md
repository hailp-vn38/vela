# 07: Admin API cho health và usage

**What to build:** Các route Admin để đọc health, ping và đọc usage. Thêm `provider_health` vào System Live. Mọi thay đổi đều additive.

**Blocked by:** 03, 05

Status: resolved

Spec: [provider-health-llm-usage](../spec.md)

- [x] `app/admin/providers/response.rs`: `managed_provider_response` thêm `health: HealthEntry | null`. `list_providers` (`app/admin/providers/mod.rs:163`) nhận query `health=up,degraded,...` và lọc sau khi gộp hai origin. `total` phản ánh kết quả đã lọc.
- [x] Route trong `app/admin/router.rs`:
  - `GET /api/admin/providers/health`
  - `POST /api/admin/providers/{key}/health/check`: 404 nếu không có provider; 409 nếu disabled
  - `GET /api/admin/providers/{key}/usage?range=24h|7d|30d&bucket=hour|day`: 400 nếu không phải LLM
  - `GET /api/admin/llm-usage?range=`
- [x] `{key}` dùng `ProviderRef::parse` (`providers/config_catalog.rs`), hỗ trợ cả `config:llm:<key>`.
- [x] System Live (`services/system/live.rs`): snapshot thêm `provider_health`, vẫn `v: 1`. Số subscriber đưa vào `ProviderHealth::set_viewers` nếu ticket 06 đã có; nếu chưa thì để TODO trong ticket 06.
- [x] Mọi route chịu middleware auth Admin hiện có (ADR 0141). Response không chứa secret hay URL có token.
- [x] Docs API trong `docs/api/` nếu có file tương ứng.
- [x] Test trong `tests/admin_api.rs`:
  - list có `health`;
  - lọc `health=`;
  - health/check cho database provider và config provider;
  - usage có số sau khi record + flush;
  - route usage cho TTS trả 400;
  - System Live có `provider_health`.
- [x] `scripts/agent-test.sh targeted admin_api vela-server` qua.

## Comments

- 2026-11-17: Thêm health vào response provider, bộ lọc sau khi gộp DB/config có `total` chính xác, các API health check/usage/aggregate, cập nhật catalog sau mutation, tích hợp health snapshot vào System Live `v: 1`, và tài liệu API. Các route nằm trong Admin router hiện có.
- Validation ban đầu: `scripts/agent-test.sh targeted admin_api vela-server` compile-fail với E0364 (re-export handler private) và E0277 (Axum không chấp nhận handler); sửa visibility và không giữ borrow `Request` qua await. Lần compile tiếp theo fail E0603 vì `RangeQuery` private qua route; đã mở visibility cần thiết.
- Validation tiếp theo chạy 52 test: 51 passed / 1 failed do kỳ vọng config provider trả key `config:vad:health_probe`, trong khi public provider response giữ key `health_probe`; sửa assertion. Lượt kế tiếp 51 passed / 1 failed vì fixture có thêm configured provider mặc định (`health=unknown` total 3 thay vì 2); sửa test kiểm tra `total` bằng số kết quả và đảm bảo có provider DB + config được tạo.
- Kết quả cuối `scripts/agent-test.sh targeted admin_api vela-server`: wrapper `RESULT: PASS (1192s)`; test binary báo `52 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 131.04s`. Hai thời lượng khác nhau được ghi nguyên trạng từ output.
- Filter cụ thể: `targeted admin_api_provider_health_is_additive_filterable_and_manual_check_is_authenticated vela-server` PASS 1/1; `targeted admin_api_provider_and_aggregate_usage_include_diagnostic_traffic_and_reject_non_llm vela-server` PASS 1/1; `targeted admin_api_system_live_snapshot_includes_provider_health_without_changing_version vela-server` PASS 1/1; `targeted llm_usage_totals_by_provider vela-server` PASS 1/1, 940 filtered.
