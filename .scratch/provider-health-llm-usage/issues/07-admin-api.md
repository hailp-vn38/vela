# 07: Admin API cho health và usage

**What to build:** Các route Admin để đọc health, ping và đọc usage. Thêm `provider_health` vào System Live. Mọi thay đổi đều additive.

**Blocked by:** 03, 05

Status: ready-for-agent

Spec: [provider-health-llm-usage](../spec.md)

- [ ] `app/admin/providers/response.rs`: `managed_provider_response` thêm `health: HealthEntry | null`. `list_providers` (`app/admin/providers/mod.rs:163`) nhận query `health=up,degraded,...` và lọc sau khi gộp hai origin. `total` phản ánh kết quả đã lọc.
- [ ] Route trong `app/admin/router.rs`:
  - `GET /api/admin/providers/health`
  - `POST /api/admin/providers/{key}/health/check`: 404 nếu không có provider; 409 nếu disabled
  - `GET /api/admin/providers/{key}/usage?range=24h|7d|30d&bucket=hour|day`: 400 nếu không phải LLM
  - `GET /api/admin/llm-usage?range=`
- [ ] `{key}` dùng `ProviderRef::parse` (`providers/config_catalog.rs`), hỗ trợ cả `config:llm:<key>`.
- [ ] System Live (`services/system/live.rs`): snapshot thêm `provider_health`, vẫn `v: 1`. Số subscriber đưa vào `ProviderHealth::set_viewers` nếu ticket 06 đã có; nếu chưa thì để TODO trong ticket 06.
- [ ] Mọi route chịu middleware auth Admin hiện có (ADR 0141). Response không chứa secret hay URL có token.
- [ ] Docs API trong `docs/api/` nếu có file tương ứng.
- [ ] Test trong `tests/admin_api.rs`:
  - list có `health`;
  - lọc `health=`;
  - health/check cho database provider và config provider;
  - usage có số sau khi record + flush;
  - route usage cho TTS trả 400;
  - System Live có `provider_health`.
- [ ] `scripts/agent-test.sh targeted admin_api vela-server` qua.

## Comments
