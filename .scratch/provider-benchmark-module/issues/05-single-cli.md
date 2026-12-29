# 05: Gộp CLI vào `provider-bench`, xoá `provider-bench-av`

**What to build:** Một binary `provider-bench` cho mọi target, với một bộ tham số. Tham số sai in usage và thoát mã 2. Xoá `bin/provider-bench-av.rs`.

**Blocked by:** 04

Status: resolved

Spec: [provider-benchmark-module](../spec.md) · ADR: [0159](../../../docs/adr/0183-provider-adapters-models-and-benchmark.md), quyết định 8

- [x] `bin/provider-bench.rs`: đọc tham số theo mục "CLI `provider-bench`" của spec. `tts` nhận `provider|delivery` và từ chối `--workload`; `asr`, `vad`, `llm` bắt buộc `--workload`; `--feed` chỉ hợp lệ với `asr`.
- [x] Thứ tự tìm config: `--config` → `VELA_CONFIG` → `config.toml`.
- [x] Mã thoát: 0 thành công, 1 benchmark lỗi, 2 tham số sai. Usage in ra stderr.
- [x] Thành công: in `PROVIDER BENCHMARK: PASS`, target, `workload_version`, `runs`, và median của 2 số đo chính (TTS: `processing_ms`, `rtf`; ASR: `wall_total_ms`, `compute_rtf`; VAD: `frame_latency_us`, `compute_rtf`; LLM: `ttft_ms`, `total_ms`). Không in JSON ra stdout.
- [x] `main` dùng `#[tokio::main(flavor = "current_thread")]`.
- [x] Xoá `bin/provider-bench-av.rs`. `Cargo.toml` giữ `[[bin]] provider-bench`. `scripts/prune-target-artifacts.py` giữ `provider_bench_av`.
- [x] Cập nhật mục "Provider benchmarks" của `README.md` (`:359-386`): mọi ví dụ dùng `provider-bench`, `--warmup-runs`, `--runs`.
- [x] Test phần đọc tham số trong binary: mỗi target đọc đúng; `tts` với `--workload` là lỗi usage; `asr` thiếu `--workload` là lỗi usage; `--feed` với `vad` là lỗi usage; tham số lạ là lỗi usage; `--runs 0` là lỗi usage.
- [x] `scripts/agent-test.sh run -- cargo test --quiet -p vela-server --bin provider-bench` và `scripts/agent-test.sh check vela-server` qua. `grep -rn "provider-bench-av" --exclude-dir=target --exclude-dir=.scratch .` chỉ còn ADR 0159.

## Comments

- 2026-11-22: Resolved on `feat/provider-benchmark-module`; implementation commit `c3ac8f3e`, integrated by `165868c5`. Binary parser tests passed (2 passed); `scripts/agent-test.sh check vela-server` passed. The repository-wide fmt check still reports the pre-existing whitespace difference in `speech_output/mod.rs`; that file was left unchanged.
