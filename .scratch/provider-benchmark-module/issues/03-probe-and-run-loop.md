# 03: Trait `Probe` và vòng đo chung

**What to build:** Trait nội bộ `Probe` với năm adapter (TTS provider, TTS delivery, ASR, VAD, LLM) trong `benchmark/probe/`, và một vòng đo chung trong `benchmark/run.rs`. Ranh giới đo không đổi. Binary vẫn gọi qua hàm tạm cho tới ticket 04.

**Blocked by:** 01

Status: resolved

Spec: [provider-benchmark-module](../spec.md) · ADR: [0159](../../../docs/adr/0183-provider-adapters-models-and-benchmark.md), quyết định 2, 3, 4

- [x] `benchmark/probe/mod.rs`: trait `Probe` như mục "`Probe` (seam nội bộ)" của spec. `pub(super)`, không re-export.
- [x] Chuyển `run_once` của TTS (`benchmark/provider/tts.rs:70`) thành adapter `TtsProbe { worker, selection, mode }`. `reset` gọi `TtsWorker::reset`, lỗi là `WorkerReset`. Giữ nguyên mọi điểm bắt đầu và kết thúc của số đo, và `invalid()`.
- [x] Chuyển `run_asr_provider`, `run_vad_provider`, `run_llm_provider` thành `AsrProbe`, `VadProbe`, `LlmProbe`. `reset` là no-op. Kiểm tra kết quả hợp lệ chuyển vào `run_once`:
  - ASR: text cuối rỗng là `Qualification` (đang ở `bin/provider-bench-av.rs:186`).
  - VAD: timeline sai là `Qualification`.
  - LLM: không có `ttft_ms` là `Qualification` (đang ở `bin/provider-bench-av.rs:160`).
- [x] Thêm `Workload`, `SessionOpen`, `Inference`, `Qualification` vào `BenchmarkErrorCategory` (bảng trong spec). Lỗi `AsrError`, `VadError`, `LlmError` map sang mã lỗi, không giữ text.
- [x] `benchmark/run.rs`: vòng đo như spec. Lỗi của lần chạy ưu tiên hơn lỗi `reset`. `RunPolicy::new(warmup_runs, runs)` trả `Config` khi `runs == 0`; `RunPolicy::default()` là 1 và 5. Mỗi mẫu mang id của item.
- [x] Tạm thời: `run_tts_benchmark` và ba hàm `run_*_provider` thành lớp mỏng gọi `Probe` + vòng đo, để hai binary chưa phải đổi. Ticket 04 xoá chúng.
- [x] Test qua interface `run` với `Probe` giả: lần khởi động không vào `samples`; số mẫu bằng `runs × items`; lỗi khởi động báo `Warmup` cả khi `reset` cũng lỗi; lỗi `reset` khi lần chạy thành công báo `WorkerReset`; `runs == 0` báo `Config`.
- [x] Viết lại các test TTS delivery và kokoro 24 kHz ở `benchmark/tests.rs` qua `TtsProbe` + `run`, giữ mọi khẳng định về số gói, độ dài audio và ranh giới đo. Xoá các test runner lẻ đã được phủ.
- [x] `scripts/agent-test.sh targeted benchmark vela-server` và `scripts/agent-test.sh check vela-server` qua.

## Comments

- 2026-11-22: Resolved on `feat/provider-benchmark-module`; implementation commit `fa069596`, integrated by `3a537361`. `scripts/agent-test.sh targeted benchmark vela-server` passed (22 passed, 1 ignored); `scripts/agent-test.sh check vela-server` passed.
