# ADR 0159 — Một module Provider Benchmark cho mọi loại provider

Status: Accepted, 2026-11-22.
Supersedes: [ADR 0047](0047-tts-provider-benchmark-boundaries.md) về phạm vi, CLI và schema report. Giữ nguyên ranh giới đo của hai mode TTS.
Keeps: [ADR 0076](0076-provider-owned-model-assets.md) (`prepare_models` là lối vào duy nhất để chuẩn bị model), [ADR 0147](0147-single-provider-adapter-registration.md) (provider được tra qua `ProviderAdapterRegistry`).

## Context

ADR 0047 chỉ định nghĩa benchmark cho TTS. Sau đó repo có thêm `provider-bench-av` cho ASR, VAD và LLM, nhưng không có ADR nào ghi lại. Hai binary nay làm cùng một việc theo hai cách khác nhau:

- **Đọc config:** `provider-bench` tìm `--config`, rồi `VELA_CONFIG`, rồi `config.toml`. `provider-bench-av` chỉ dùng `--config` hoặc `config.toml`.
- **Chuẩn bị model:** TTS gọi `prepare_models` và đo `model_preparation_ms`. ASR và VAD dựng provider thẳng, nên lỗi nếu model chưa có và không có số đo lúc khởi tạo.
- **Vòng đo:** TTS cho phép `--warmup-runs 0`, mặc định 5 lần đo. `provider-bench-av` bắt buộc ít nhất 1 lần khởi động, mặc định 1 lần đo, và dùng tên tham số khác (`--warmup`, `--iterations`).
- **Report:** TTS ghi file nguyên tử, cần `--overwrite` khi file đã có, report lỗi chỉ chứa mã lỗi. `provider-bench-av` ghi đè thẳng, và lỗi in cả đường dẫn file WAV.
- **Thống kê:** `summarize` luôn trả p95 và p99, trái với quy tắc "p95 chỉ khi có từ 20 mẫu" của ADR 0047. Hàm này cũng panic khi không có mẫu nào.

Vòng đo, thống kê, phân loại lỗi và ghi report đều nằm trong binary. Vì vậy `provider-bench-av` và `provider-runtime-bench` không có test nào.

Trường `comparison_qualified` của ADR 0047 đã bị xoá ở commit `626d1cc3`: kể từ ADR 0076, model đã kiểm tra và model đã tải là một khái niệm. ADR 0047 chưa ghi nhận việc này.

## Decision

1. **`benchmark` là một module sâu, interface gồm ba phần:**
   - `prepare(target, config_path, workload, registry)` đọc config, chọn provider mặc định của loại đó, gọi `prepare_models`, dựng provider và mở worker. Kết quả là `PreparedBenchmark` mang số đo lúc khởi tạo.
   - `PreparedBenchmark::run(RunPolicy)` chạy các lần khởi động (không tính vào thống kê), rồi các lần đo, kiểm tra từng kết quả và trả `Report`.
   - `ReportSink::publish` ghi report thành công hoặc report lỗi.

   Lỗi ở mọi bước là một `BenchmarkErrorCategory` ổn định.
2. **Target là một enum đóng:** `TtsProvider`, `TtsDelivery`, `Asr { feed }`, `Vad`, `Llm`. Mỗi target là một adapter của trait nội bộ `Probe` (`run_once`, `reset`, `summarize`). `Probe` không thuộc interface. Caller chỉ chọn target.
3. **Ranh giới đo của TTS giữ nguyên ADR 0047.** Mode `provider` dừng ở PCM cuối cùng của provider. Mode `delivery` dừng ở gói Opus chuẩn cuối cùng. Ranh giới của ASR, VAD và LLM giữ như runner hiện tại.
4. **Một chính sách chạy cho mọi target.**
   - Mặc định 1 lần khởi động và 5 lần đo. Cho phép 0 lần khởi động. Số lần đo phải ≥ 1.
   - Mỗi lần là một lượt qua toàn bộ item của workload. Mỗi mẫu mang id của item.
5. **Một schema report, `schema_version = 2`.**
   - Phần khung chung gồm: `status`, `target`, `workload_version`, `adapter`, `model_identity`, `warmup_runs`, `runs`, `cold`, `metrics`, `samples`, `overall_elapsed_ms`.
   - `metrics` có kiểu riêng cho từng target.
   - `MetricSummary` chỉ có `p95` khi có ≥ 20 mẫu và chỉ có `p99` khi có ≥ 100 mẫu.
   - Không có trường `comparison_qualified`.
6. **Quy tắc bảo mật của ADR 0047 áp dụng cho mọi target.** Report và stdout không chứa text của workload, audio, text model trả ra, đường dẫn file, secret, endpoint hay text lỗi thô. Lỗi chỉ được báo bằng mã lỗi. Report ghi nguyên tử, cần `--overwrite` để thay file đã có, và không bỏ lại file tạm.
7. **Workload là file JSON có phiên bản trong `benchmarks/performance_tester/workloads/`.** Workload TTS được nhúng vào binary bằng `include_str!` và không ghi đè được. ASR, VAD và LLM nhận `--workload`.
8. **Một CLI:** `provider-bench <tts provider|tts delivery|asr|vad|llm>`, với `--config`, `--workload`, `--feed`, `--warmup-runs`, `--runs`, `--output`, `--overwrite`. Tham số sai thì in usage ra stderr và thoát với mã 2. Benchmark lỗi thì thoát với mã 1. Binary `provider-bench-av` bị xoá.
9. **`provider-runtime-bench` vẫn là công cụ riêng.** Nó đo thời gian nạp và RAM của runtime qua `FactoryMaterializer`, không đo lần chạy của provider. Nó chỉ dùng chung `ReportSink`.

## Considered Options

- **Giữ hai binary, rút helper chung:** ít thay đổi CLI hơn, nhưng vòng đo và quy tắc report vẫn phải giữ đồng bộ bằng tay ở hai nơi, và binary vẫn không test được.
- **`BenchmarkPlan` có kiểu riêng cho từng target, không dùng trait `Probe`:** caller phải biết kiểu của từng target, nên interface rộng gấp năm lần. Vòng đo chung cũng phải viết bằng macro hoặc lặp lại.
- **Đưa `provider-runtime-bench` vào làm một target:** nó cần `FactoryMaterializer` và đo RAM của cả process, không có khái niệm lần chạy hay workload. Ép vào `Probe` sẽ làm interface nông đi.
- **Giữ schema v1 cho TTS, chỉ thêm schema mới cho các target khác:** hai schema song song vẫn cần hai đường ghi report.

## Consequences

- Người dùng đang gọi `provider-bench-av`, hoặc đang đọc JSON schema v1, phải đổi theo. Trong repo, mục "Provider benchmarks" của `README.md` nhắc tới binary cũ và được cập nhật cùng thay đổi. `scripts/prune-target-artifacts.py` giữ tên `provider_bench_av` để vẫn dọn được artifact cũ trong `target/`. Không có script nào đọc JSON report.
- ASR và VAD nay tải model còn thiếu trước khi chạy và báo `model_preparation_ms`.
- Test đi qua `prepare` và `run` bằng các adapter `qualification_*` (feature `qualification-providers`), và qua `run` bằng `Probe` giả. Các test runner lẻ trong `benchmark/tests.rs` bị thay bằng các test này.
- Khi ADR này được chấp nhận, ADR 0047 đổi Status thành `Superseded by ADR 0159`, và mục Provider Benchmark trong `CONTEXT.md` được viết lại cho mọi loại provider.
