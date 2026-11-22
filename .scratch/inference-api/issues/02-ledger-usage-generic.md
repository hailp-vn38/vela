# 02: Ledger usage generic

Status: ready-for-agent

**What to build:** Làm `LlmUsageLedger` generic theo khoá bucket và nơi flush, để ledger theo provider hiện có và ledger theo Inference API Key (ticket 06) dùng chung code gộp theo giờ, batch, flush định kỳ và flush khi shutdown. Thêm `UsageSource::InferenceApi`.

Xem spec: [Refactor hỗ trợ](../spec.md#refactor-hỗ-trợ), ADR 0160 mục 9, ADR 0152.

**Blocked by:** —

## Chi tiết

- Nguồn: `crates/vela-server/src/services/llm_usage/mod.rs` (`UsageEntry` `:31`, `record` `:241`, parse source `:377`), flush qua `database/llm_usage/mod.rs:95` (`upsert_usage_buckets`).
- Tách phần gộp: `UsageLedger<K: BucketKey, S: UsageSink<K>>`. `BucketKey` gồm khoá nghiệp vụ và `hour_start`. `UsageSink::flush(&self, buckets: Vec<(K, UsageCounts)>)` ghi SQLite. Giữ nguyên `LlmUsageLedger` là alias hoặc wrapper mỏng để caller hiện có không phải đổi.
- `UsageCounts` dùng chung: `requests`, `failures`, `unknown_usage`, bốn cột token.
- Thêm `UsageSource::InferenceApi` với `as_str() = "inference_api"` và arm trong `parse`. Admin Web có danh sách nhãn source cho trang provider usage (`src/i18n/provider-usage.ts` hoặc tương tự): thêm nhãn en/vi cho `inference_api` nếu danh sách là đóng.
- Chưa tạo bảng hay sink cho key ở ticket này.

## Acceptance

- [ ] Ledger theo provider chạy qua code generic; số liệu `llm_usage_hourly` không đổi cho cùng chuỗi entry (test hiện có pass).
- [ ] Test cho phần generic dùng sink giả trong bộ nhớ: gộp cùng giờ, tách khác giờ, flush khi shutdown không mất entry.
- [ ] `UsageSource::InferenceApi` round-trip qua `as_str`/`parse` và serde.
- [ ] `scripts/agent-test.sh targeted llm_usage vela-server` pass.

## Comments
