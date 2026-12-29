# 03: LLM Usage Ledger: migration, domain module, flush

**What to build:** Module `LlmUsageLedger`: gom usage trong RAM theo bucket giờ, flush định kỳ vào SQLite, truy vấn được cả phần chưa flush. Chưa nối vào LLM nào.

**Blocked by:** —

Status: resolved

Spec: [provider-health-llm-usage](../spec.md)

- [x] Migration `crates/vela-server/migrations/0145_llm_usage_hourly.sql` (forward-only, ADR 0063). Bảng `llm_usage_hourly` theo [tài liệu thiết kế §4.3](../../../docs/adr/0184-provider-runtime-memory-and-health.md): PK `(provider_key, model, source, hour_start)`, `WITHOUT ROWID`, index `hour_start`, không FK. Kiểm số migration còn trống lúc làm.
- [x] `database/llm_usage/mod.rs` chứa toàn bộ SQL:
  - `upsert_usage_buckets(&Database, &[UsageBucketRow])`: một transaction, `ON CONFLICT DO UPDATE SET col = col + excluded.col`;
  - `usage_series(&Database, UsageFilter)` group theo hour/day;
  - `usage_breakdown` theo model và source;
  - `usage_totals_by_provider`;
  - `delete_usage_before(&Database, hour_start)`.
- [x] `services/llm_usage/mod.rs`:
  - `UsageEntry { provider_key, provider_id: Option<i64>, model, source: UsageSource, outcome: Ok(Option<TokenUsage>) | Failed }`;
  - `LlmUsageLedger::record(&self, entry)`: O(1), không await, dùng `Mutex<HashMap<BucketKey, Counters>>`;
  - `query(filter) -> UsageReport { totals, series, by_model, by_source }`, cộng thêm phần trong RAM;
  - `flush()`.
- [x] Nếu ticket 01 chưa merge thì `UsageSource` và `TokenUsage` cần định nghĩa ở đây. Đặt `UsageSource` trong `providers/llm/mod.rs`, cạnh `TokenUsage`.
- [x] Task nền flush mỗi 30s. Flush cuối khi graceful shutdown, đăng ký với lifecycle hiện có (ADR 0028). Flush lỗi: giữ bucket trong RAM để lần sau thử lại, log `llm_usage_flush_failed`, không panic.
- [x] Retention: xoá hàng cũ hơn 180 ngày, nối vào job dọn dẹp/retention hiện có.
- [ ] `requests` tăng cho mọi outcome. `failed_requests` tăng khi `Failed`. `usage_unknown` tăng khi `Ok(None)`.
- [x] Test với SQLite tạm:
  - record + flush + query;
  - hai lần flush cùng bucket thì cộng dồn;
  - query gồm phần chưa flush;
  - ranh giới giờ UTC;
  - flush lỗi giữ dữ liệu;
  - retention.
- [x] `scripts/agent-test.sh targeted llm_usage vela-server` qua.

## Comments

- `UsageSource` được thêm cạnh `TokenUsage`; `LlmUsageLedger` gộp request trong RAM theo provider/model/source/giờ UTC và query cộng cả phần chưa flush. SQL chỉ nằm trong `database/llm_usage/`; ledger flush theo chu kỳ 30 giây và shutdown có giới hạn theo cùng grace deadline với lifecycle. Pending batch được khôi phục cả khi SQL lỗi hoặc future flush bị huỷ.
- Usage retention 180 ngày chạy cùng daily `HistoryArchive::RetentionCleaner`; migration 0145 không khai foreign key để provider có thể bị xoá theo ADR 0070.
- Validation đầu tiên compile-fail vì `UsageSource::parse` khai báo `const` nhưng compiler hiện tại không hỗ trợ `str` pattern matching trong const fn; sửa thành hàm thường. Kết quả cuối: `scripts/agent-test.sh targeted llm_usage vela-server` PASS, 9 passed, 0 failed, 908 filtered; bao gồm pending query, cộng dồn sau flush, unknown/failure counts, lỗi và cancellation flush, ranh giới UTC, retention và graceful-shutdown flush.
- `scripts/agent-test.sh run -- rustfmt --edition 2024 --config skip_children=true ...` PASS; `scripts/agent-test.sh run -- git diff --check` PASS.
