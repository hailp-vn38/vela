# 06: `provider-runtime-bench` ghi report qua `ReportSink`

**What to build:** `provider-runtime-bench` nhận `--output P` và `--overwrite`, ghi JSON qua `ReportSink`. Không có `--output` thì vẫn in JSON ra stdout. Cách đo và schema riêng (`schema_version: 2`) không đổi.

**Blocked by:** 02

Status: ready-for-agent

Spec: [provider-benchmark-module](../spec.md) · ADR: [0159](../../../docs/adr/0159-single-provider-benchmark-module.md), quyết định 9

- [ ] `bin/provider-runtime-bench.rs`: thêm `--output`, `--overwrite` vào vòng đọc tham số (`:29-44`). Có `--output` thì `ReportSink::publish`; không thì `println!` như cũ.
- [ ] Không đổi tên trường hay giá trị trong JSON hiện tại.
- [ ] Test phần đọc tham số: `--output` thiếu giá trị là lỗi; `--overwrite` không có `--output` vẫn hợp lệ và không làm gì.
- [ ] `scripts/agent-test.sh run -- cargo test --quiet -p vela-server --bin provider-runtime-bench` và `scripts/agent-test.sh check vela-server` qua.

## Comments
