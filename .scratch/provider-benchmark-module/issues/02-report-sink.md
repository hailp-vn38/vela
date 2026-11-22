# 02: `ReportSink` dùng chung cho mọi benchmark

**What to build:** Module `benchmark/sink.rs` với `ReportSink::new(output, overwrite)`, `publish(&impl Serialize)` và `publish_failure(category)`. Ghi nguyên tử, cần `--overwrite` để thay file đã có, luôn dọn file tạm. Cả `provider-bench` và `provider-bench-av` dùng nó.

**Blocked by:** —

Status: ready-for-agent

Spec: [provider-benchmark-module](../spec.md) · ADR: [0159](../../../docs/adr/0159-single-provider-benchmark-module.md), quyết định 6

- [ ] Chuyển `write_json_value` (`bin/provider-bench.rs:183-216`) vào `benchmark/sink.rs`. `publish` gọi nó; không có output thì không làm gì.
- [ ] Dọn file tạm: xoá `.<name>.<pid>.tmp` khi ghi, `sync_all`, `hard_link` hoặc `rename` lỗi.
- [ ] `publish_failure(category)` ghi `{"schema_version": 1, "status": "failed", "error_category": "…"}` (schema v1 tới ticket 04), bỏ qua lỗi ghi, không ghi khi `category == OutputIo`.
- [ ] `bin/provider-bench.rs`: `main` và `run` dùng `ReportSink`. Xoá `write_json`, `write_failure`, `write_json_value`.
- [ ] `bin/provider-bench-av.rs`: thêm `--overwrite`; `publish` (`:358`) ghi qua `ReportSink` khi có `--output`, không có thì vẫn in JSON ra stdout như cũ.
- [ ] `bin/provider-bench-av.rs:341`: thông báo lỗi WAV không in đường dẫn. Dùng id của item thay vào.
- [ ] Chuyển 4 test ghi file từ `bin/provider-bench.rs` sang `sink.rs`. Thêm: file tạm không còn sau khi publish thành công; file tạm không còn khi publish lỗi vì file đích đã có; `publish_failure` không ghi khi lỗi gốc là `OutputIo`.
- [ ] `scripts/agent-test.sh targeted sink vela-server` và `scripts/agent-test.sh check vela-server` qua.

## Comments
