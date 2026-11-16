# 06: Health probe và lịch probe

**What to build:** Probe thật theo adapter, khai trong Provider Adapter Registration. Task nền chạy theo lịch đang dùng / không dùng. `MeteredLlm` báo tín hiệu traffic cho Health.

**Blocked by:** 04, 05

Status: ready-for-agent

Spec: [provider-health-llm-usage](../spec.md)

- [ ] `providers/registry.rs`: registration có thêm `health_probe: HealthProbe` (`Remote(fn(&TypedConfig, &ResolvedCredential, &reqwest::Client) -> ProbeFuture) | LocalRuntime | None`).
- [ ] Probe theo adapter, đúng bảng trong spec:
  - `openai`: `GET /models`;
  - `llm_gateway`: kiểm pool trong RAM qua `services/llm_gateway`, không gọi mạng;
  - `opencode_free`;
  - Remote TTS: `/health`;
  - local: `LocalRuntime` đọc `ProviderRuntimeManager::inspect`.
  Probe không materialize, không ghi Ledger.
- [ ] Map lỗi HTTP: 401/403 → `Unauthorized`; 429 → `RateLimited`; 5xx → `UpstreamError`; connect/DNS/TLS → `Unreachable`; quá 5s → `Timeout`.
- [ ] Lấy credential qua đường resolve secret hiện có (ADR 0061/0083). Không log secret.
- [ ] Phân loại "đang dùng": provider được bind bởi Template, Agent, Background default (orchestrator, wiki_chat, worker LLM) hoặc Subagent; hoặc có traffic trong `usage_window`. Lấy binding bằng một truy vấn trong `database/` và cache theo chu kỳ.
- [ ] Task nền:
  - lịch 5 phút cho provider đang dùng; backoff 1/2/4/5 phút khi `Down`;
  - bỏ qua nếu có traffic trong chu kỳ;
  - jitter ±20%; tối đa 4 probe đồng thời; không retry;
  - provider không dùng chỉ probe lazy khi `viewers > 0` và entry cũ hơn `stale_after`;
  - `ProviderHealth::set_viewers(n)` để System Live (ticket 07) báo số subscriber.
- [ ] Config `[provider_health]` có `enabled`, `used_interval`, `stale_after`, `usage_window`, kèm validation. Cập nhật `config.example.toml`.
- [ ] Nối `MeteredLlm.observer` → `ProviderHealth::observe`, và `gateway_executor` → `observe`.
- [ ] Gọi `sync_catalog` khi khởi động và sau mỗi mutation provider của Admin.
- [ ] Test với fake clock và fake prober/HTTP server cục bộ:
  - provider đang dùng được probe sau 5 phút ±jitter;
  - provider không dùng không bị probe khi không có viewer, bị probe khi có viewer và stale;
  - disabled không bao giờ bị probe;
  - backoff khi Down;
  - traffic thì bỏ qua probe;
  - map lỗi HTTP;
  - probe `openai` dùng đúng Bearer.
- [ ] `scripts/agent-test.sh targeted health vela-server` qua.

## Comments
