# 06: `provider-runtime-bench` ghi report qua `ReportSink`

**What to build:** `provider-runtime-bench` nhận `--output P` và `--overwrite`, ghi JSON qua `ReportSink`. Không có `--output` thì vẫn in JSON ra stdout. Cách đo và schema riêng (`schema_version: 2`) không đổi.

**Blocked by:** 02

Status: resolved

Spec: [provider-benchmark-module](../spec.md) · ADR: [0159](../../../docs/adr/0183-provider-adapters-models-and-benchmark.md), quyết định 9

- [x] `bin/provider-runtime-bench.rs`: thêm `--output`, `--overwrite` vào vòng đọc tham số (`:29-44`). Có `--output` thì `ReportSink::publish`; không thì `println!` như cũ.
- [x] Không đổi tên trường hay giá trị trong JSON hiện tại.
- [x] Test phần đọc tham số: `--output` thiếu giá trị là lỗi; `--overwrite` không có `--output` vẫn hợp lệ và không làm gì.
- [x] `scripts/agent-test.sh run -- cargo test --quiet -p vela-server --bin provider-runtime-bench` và `scripts/agent-test.sh check vela-server` qua.

## Comments

- 2026-11-22: Resolved on `feat/provider-benchmark-module`; implementation commit `b7926d6b`, integrated by `ba5f69a8`. Runtime binary test passed (2 passed); `scripts/agent-test.sh check vela-server` passed.
