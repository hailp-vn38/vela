# 01: `summarize` an toàn khi rỗng và quy tắc p95/p99

**What to build:** `summarize` trả `Option<MetricSummary>`, không panic khi không có mẫu. `p95` chỉ có khi có ≥ 20 mẫu, `p99` chỉ có khi có ≥ 100 mẫu. Chưa đổi interface nào khác của module.

**Blocked by:** —

Status: ready-for-agent

Spec: [provider-benchmark-module](../spec.md) · ADR: [0159](../../../docs/adr/0159-single-provider-benchmark-module.md), quyết định 5

- [ ] `benchmark/stats.rs:13`: `summarize(values) -> Option<MetricSummary>`, trả `None` khi rỗng. `p95`, `p99` thành `Option<f64>` với `#[serde(skip_serializing_if = "Option::is_none")]`. Giữ cách tính nearest-rank, `p50` và `median` như cũ.
- [ ] Caller trong `benchmark/provider/tts.rs` (`run_tts_benchmark`): `processing_ms`, `rtf` đã có ≥ 1 mẫu nên `expect` kèm lý do; `ttfa_ms`, `first_packet_ms`, `synthesis_with_delivery_ms`, `delivery_total_ms` dùng thẳng `Option`.
- [ ] Caller trong `bin/provider-bench-av.rs`: bỏ `summary()` và `optional_summary()` (`:351-357`), dùng `summarize` trực tiếp. Trường bắt buộc trong `*BenchmarkResult` giữ kiểu `MetricSummary`, lấy bằng `expect` vì đã có ≥ 1 mẫu.
- [ ] Test trong `benchmark/tests.rs`: rỗng trả `None`; 5 mẫu không có `p95`/`p99` trong JSON; 20 mẫu có `p95`, không có `p99`; 100 mẫu có cả hai; `median` của số mẫu chẵn là trung bình hai giá trị giữa.
- [ ] `scripts/agent-test.sh targeted benchmark vela-server` qua. `scripts/agent-test.sh check vela-server` qua (cả hai binary còn build).

## Comments
