# 06: Health probe và lịch probe

**What to build:** Probe thật theo adapter, khai trong Provider Adapter Registration. Task nền chạy theo lịch đang dùng / không dùng. `MeteredLlm` báo tín hiệu traffic cho Health.

**Blocked by:** 04, 05

Status: resolved

Spec: [provider-health-llm-usage](../spec.md)

- [x] `providers/registry.rs`: registration có thêm `health_probe: HealthProbe` (`Remote(fn(&TypedConfig, &ResolvedCredential, &reqwest::Client) -> ProbeFuture) | LocalRuntime | None`).
- [x] Probe theo adapter, đúng bảng trong spec:
  - `openai`: `GET /models`;
  - `llm_gateway`: kiểm pool trong RAM qua `services/llm_gateway`, không gọi mạng;
  - `opencode_free`;
  - Remote TTS: `/health`;
  - local: `LocalRuntime` đọc `ProviderRuntimeManager::inspect`.
  Probe không materialize, không ghi Ledger.
- [x] Map lỗi HTTP: 401/403 → `Unauthorized`; 429 → `RateLimited`; 5xx → `UpstreamError`; connect/DNS/TLS → `Unreachable`; quá 5s → `Timeout`.
- [x] Lấy credential qua đường resolve secret hiện có (ADR 0061/0083). Không log secret.
- [x] Phân loại "đang dùng": provider được bind bởi Template, Agent, Background default (orchestrator, wiki_chat, worker LLM) hoặc Subagent; hoặc có traffic trong `usage_window`. Lấy binding bằng một truy vấn trong `database/` và cache theo chu kỳ.
- [x] Task nền:
  - lịch 5 phút cho provider đang dùng; backoff 1/2/4/5 phút khi `Down`;
  - bỏ qua nếu có traffic trong chu kỳ;
  - jitter ±20%; tối đa 4 probe đồng thời; không retry;
  - provider không dùng chỉ probe lazy khi `viewers > 0` và entry cũ hơn `stale_after`;
  - `ProviderHealth::set_viewers(n)` để System Live (ticket 07) báo số subscriber.
- [x] Config `[provider_health]` có `enabled`, `used_interval`, `stale_after`, `usage_window`, kèm validation. Cập nhật `config.example.toml`.
- [x] Nối `MeteredLlm.observer` → `ProviderHealth::observe`, và `gateway_executor` → `observe`.
- [x] Gọi `sync_catalog` khi khởi động và sau mỗi mutation provider của Admin.
- [x] Test với fake clock và fake prober/HTTP server cục bộ:
  - provider đang dùng được probe sau 5 phút ±jitter;
  - provider không dùng không bị probe khi không có viewer, bị probe khi có viewer và stale;
  - disabled không bao giờ bị probe;
  - backoff khi Down;
  - traffic thì bỏ qua probe;
  - map lỗi HTTP;
  - probe `openai` dùng đúng Bearer.
- [x] `scripts/agent-test.sh targeted health vela-server` qua.

## Comments

- Implemented in `feat/provider-health-llm-usage-06`; dependency commit `3f2f06b5` is merged as the shared ledger ancestor. The earlier duplicate cherry-pick was reverted before merging the original commit; no ledger changes are duplicated in the final tree.
- Focused gates passed: `targeted health` (PASS; 2 lib tests and 1 integration test shown by the wrapper), `targeted health_` (PASS; 1 integration test; lib selector had 0 matching names), `targeted provider_health_` (PASS 14/14), and `targeted provider_health_metered_llm_reports_success_and_classified_provider_failure` (PASS 1/1).
- `targeted health` initially exposed missing `provider_health` fields in the `ws_protocol` and lifecycle AppConfig fixtures, which were added. A later compile failure from a crate-private helper being publicly re-exported was fixed by narrowing the helper exports. Re-running the required selector passed.
- Coverage includes bounded/jittered schedule decision seams, lazy viewer/stale gating, disabled and traffic skips, Down backoff, probe semaphore capacity, local runtime state mapping, in-memory gateway pool reads without advancing cursors, HTTP failure mapping, Bearer authorization, model availability, and MeteredLlm observer signals.
- Adapter paths not exercised against live providers: the OpenCode Free endpoint and ChillAudio remote `/health` transport use the shared HTTP probe helper; their real upstream availability remains outside this local gate.
