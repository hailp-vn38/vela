# 02: `ReportSink` dùng chung cho mọi benchmark

**What to build:** Module `benchmark/sink.rs` với `ReportSink::new(output, overwrite)`, `publish(&impl Serialize)` và `publish_failure(category)`. Ghi nguyên tử, cần `--overwrite` để thay file đã có, luôn dọn file tạm. Cả `provider-bench` và `provider-bench-av` dùng nó.

**Blocked by:** —

Status: resolved

Spec: [provider-benchmark-module](../spec.md) · ADR: [0159](../../../docs/adr/0183-provider-adapters-models-and-benchmark.md), quyết định 6

- [x] Chuyển `write_json_value` (`bin/provider-bench.rs:183-216`) vào `benchmark/sink.rs`. `publish` gọi nó; không có output thì không làm gì.
- [x] Dọn file tạm: xoá `.<name>.<pid>.tmp` khi ghi, `sync_all`, `hard_link` hoặc `rename` lỗi.
- [x] `publish_failure(category)` ghi `{"schema_version": 1, "status": "failed", "error_category": "…"}` (schema v1 tới ticket 04), bỏ qua lỗi ghi, không ghi khi `category == OutputIo`.
- [x] `bin/provider-bench.rs`: `main` và `run` dùng `ReportSink`. Xoá `write_json`, `write_failure`, `write_json_value`.
- [x] `bin/provider-bench-av.rs`: thêm `--overwrite`; `publish` (`:358`) ghi qua `ReportSink` khi có `--output`, không có thì vẫn in JSON ra stdout như cũ.
- [x] `bin/provider-bench-av.rs:341`: thông báo lỗi WAV không in đường dẫn. Dùng id của item thay vào.
- [x] Chuyển 4 test ghi file từ `bin/provider-bench.rs` sang `sink.rs`. Thêm: file tạm không còn sau khi publish thành công; file tạm không còn khi publish lỗi vì file đích đã có; `publish_failure` không ghi khi lỗi gốc là `OutputIo`.
- [x] `scripts/agent-test.sh targeted sink vela-server` và `scripts/agent-test.sh check vela-server` qua.

## Comments

- 2026-11-22: Resolved on `feat/provider-benchmark-module`; implementation commit `70133e90`, integrated by `dbf2ba7f`. `scripts/agent-test.sh targeted sink vela-server` passed (7 passed); `scripts/agent-test.sh check vela-server` passed.
