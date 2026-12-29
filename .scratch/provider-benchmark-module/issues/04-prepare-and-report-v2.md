# 04: `prepare`, `Workload` và `Report` schema v2

**What to build:** Interface công khai của module: `Target`, `Workload`, `prepare(target, config_path, workload, registry)`, `PreparedBenchmark::run(policy)` và một kiểu `Report` schema v2. Mọi target gọi `prepare_models` và báo số đo lúc khởi tạo. Hai binary chuyển sang interface này.

**Blocked by:** 02, 03

Status: resolved

Spec: [provider-benchmark-module](../spec.md) · ADR: [0159](../../../docs/adr/0183-provider-adapters-models-and-benchmark.md), quyết định 1, 5, 7

- [x] Trước khi code: kiểm tra `AppConfig::load_for_benchmark` nhận config chỉ khai báo adapter `qualification_*` (feature `qualification-providers`). Ghi kết quả vào Comments. Nếu `validate_providers` từ chối, dừng và báo lại.
- [x] `Target` và `Target::config_target()` như spec.
- [x] `benchmark/workload.rs`:
  - Tạo `benchmarks/performance_tester/workloads/tts-vi-v1.json` chứa đúng text của `TTS_WORKLOAD` hiện tại. `Workload::builtin_tts()` đọc nó bằng `include_str!`. Xoá hằng `TTS_WORKLOAD`.
  - `Workload::load(target, path)`: chuyển `load_workload`, `load_audio`, `read_canonical_wav` và phần đọc LLM từ `bin/provider-bench-av.rs`. Kiểm tra khung 960/512 mẫu khi đọc. Lỗi là `Workload`, không mang đường dẫn.
- [x] `benchmark/prepare.rs`: các bước 1-6 của mục "`prepare`" trong spec. Chuyển phần chọn `TtsSelection` từ `bin/provider-bench.rs:94-118`. ASR và VAD gọi `prepare_models` lần đầu.
- [x] `benchmark/report.rs`: `Report`, `ColdMetrics`, `TargetMetrics` (untagged), report lỗi, `schema_version = 2`. Xoá `TtsBenchmarkResult`, `AsrBenchmarkResult`, `VadBenchmarkResult`, `LlmBenchmarkResult`. `ReportSink::publish_failure` nhận thêm `target` và ghi schema v2.
- [x] Xoá các hàm tạm của ticket 03 (`run_tts_benchmark`, `run_*_provider`). `mod.rs` chỉ re-export interface trong spec.
- [x] `bin/provider-bench.rs` và `bin/provider-bench-av.rs` gọi `prepare` + `run` + `ReportSink`. Giữ CLI hiện tại của từng binary; ticket 05 mới gộp. `provider-bench-av` đọc `VELA_CONFIG` như `provider-bench`.
- [x] Test tích hợp `tests/provider_benchmark.rs`, chạy với `--features qualification-providers`, config tạm chỉ khai báo adapter `qualification_*`: mỗi target trả `Report` có `target`, `workload_version`, `adapter`, `cold.model_preparation_ms`, `cold.provider_build_and_readiness_ms` và số mẫu đúng; TTS có `cold.worker_open_ms`; config sai trả `Config`; workload sai trả `Workload`; JSON không chứa text workload, đường dẫn config hay đường dẫn workload.
- [x] `scripts/agent-test.sh targeted benchmark vela-server`, `scripts/agent-test.sh run -- cargo test --quiet -p vela-server --features qualification-providers --test provider_benchmark` và `scripts/agent-test.sh check vela-server` qua.

## Comments

- 2026-11-22: Gate trước code đạt. Qua `scripts/agent-test.sh run -- cargo test --quiet -p vela-server --features qualification-providers --test provider_benchmark_gate`: `AppConfig::load_for_benchmark` chấp nhận config chỉ khai báo bốn adapter `qualification_*` cho cả năm `BenchmarkTarget` (bao gồm TTS delivery). Không cần sửa `validate_providers`.
- 2026-11-22: Integration ticket04 hoàn tất. `scripts/agent-test.sh targeted benchmark vela-server` PASS (13 passed, 1 ignored); lệnh integration qualification PASS (2 passed); `scripts/agent-test.sh check vela-server` PASS.

- 2026-11-22: Resolved on `feat/provider-benchmark-module`; implementation commit `7fd41131`, integrated by `8216adbe`. Final gates passed: targeted benchmark (13 passed, 1 ignored), qualification integration (2 passed), `check vela-server`, and `package vela-server` (675s).
