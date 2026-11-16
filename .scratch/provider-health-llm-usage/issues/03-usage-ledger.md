# 03: LLM Usage Ledger: migration, domain module, flush

**What to build:** Module `LlmUsageLedger`: gom usage trong RAM theo bucket giờ, flush định kỳ vào SQLite, truy vấn được cả phần chưa flush. Chưa nối vào LLM nào.

**Blocked by:** —

Status: ready-for-agent

Spec: [provider-health-llm-usage](../spec.md)

- [ ] Migration `crates/vela-server/migrations/0145_llm_usage_hourly.sql` (forward-only, ADR 0063). Bảng `llm_usage_hourly` theo [tài liệu thiết kế §4.3](../../../docs/provider-health-and-llm-usage-design.md): PK `(provider_key, model, source, hour_start)`, `WITHOUT ROWID`, index `hour_start`, không FK. Kiểm số migration còn trống lúc làm.
- [ ] `database/llm_usage/mod.rs` chứa toàn bộ SQL:
  - `upsert_usage_buckets(&Database, &[UsageBucketRow])`: một transaction, `ON CONFLICT DO UPDATE SET col = col + excluded.col`;
  - `usage_series(&Database, UsageFilter)` group theo hour/day;
  - `usage_breakdown` theo model và source;
  - `usage_totals_by_provider`;
  - `delete_usage_before(&Database, hour_start)`.
- [ ] `services/llm_usage/mod.rs`:
  - `UsageEntry { provider_key, provider_id: Option<i64>, model, source: UsageSource, outcome: Ok(Option<TokenUsage>) | Failed }`;
  - `LlmUsageLedger::record(&self, entry)`: O(1), không await, dùng `Mutex<HashMap<BucketKey, Counters>>`;
  - `query(filter) -> UsageReport { totals, series, by_model, by_source }`, cộng thêm phần trong RAM;
  - `flush()`.
- [ ] Nếu ticket 01 chưa merge thì `UsageSource` và `TokenUsage` cần định nghĩa ở đây. Đặt `UsageSource` trong `providers/llm/mod.rs`, cạnh `TokenUsage`.
- [ ] Task nền flush mỗi 30s. Flush cuối khi graceful shutdown, đăng ký với lifecycle hiện có (ADR 0028). Flush lỗi: giữ bucket trong RAM để lần sau thử lại, log `llm_usage_flush_failed`, không panic.
- [ ] Retention: xoá hàng cũ hơn 180 ngày, nối vào job dọn dẹp/retention hiện có.
- [ ] `requests` tăng cho mọi outcome. `failed_requests` tăng khi `Failed`. `usage_unknown` tăng khi `Ok(None)`.
- [ ] Test với SQLite tạm:
  - record + flush + query;
  - hai lần flush cùng bucket thì cộng dồn;
  - query gồm phần chưa flush;
  - ranh giới giờ UTC;
  - flush lỗi giữ dữ liệu;
  - retention.
- [ ] `scripts/agent-test.sh targeted llm_usage vela-server` qua.

## Comments
