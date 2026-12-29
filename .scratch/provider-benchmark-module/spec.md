# Provider Benchmark Module: một module đo hiệu năng cho mọi loại provider

Status: resolved

Nguồn: rà soát flow benchmark ngày 2026-11-22. Quyết định: [ADR 0159](../../docs/adr/0183-provider-adapters-models-and-benchmark.md), thay thế phạm vi, CLI và schema của [ADR 0047](../../docs/adr/0183-provider-adapters-models-and-benchmark.md) nhưng giữ ranh giới đo TTS. Giữ [ADR 0076](../../docs/adr/0183-provider-adapters-models-and-benchmark.md) (`prepare_models`). Từ vựng: [CONTEXT.md](../../CONTEXT.md) (Provider Benchmark, Provider Model Preparation, Typed Provider Configuration).

Đường dẫn tính từ `crates/vela-server/src/`. Số dòng đúng tại ngày lập (2026-11-22).

## Problem Statement

Module `benchmark/` chỉ giữ các runner đo một lần chạy (`provider/{tts,asr,vad,llm}.rs`), thống kê và kiểu report. Mọi thứ còn lại nằm trong hai binary và lệch nhau:

| Việc | `bin/provider-bench.rs` (TTS) | `bin/provider-bench-av.rs` (ASR, VAD, LLM) |
|---|---|---|
| Thứ tự tìm config | `--config` → `VELA_CONFIG` → `config.toml` (`:82-87`) | `--config` → `config.toml` (`:265`) |
| Chuẩn bị model | `prepare_models`, đo `model_preparation_ms` (`:127-130`) | Không gọi. Dựng provider thẳng (`:178`, `:231`) |
| Vòng đo | Trong `run_tts_benchmark` (`benchmark/provider/tts.rs:13`) | Lặp lại 3 lần trong `run_llm`, `run_asr`, `run_vad` |
| Mặc định | 1 lần khởi động, 5 lần đo, cho phép 0 lần khởi động | 1 lần khởi động, 1 lần đo, từ chối 0 lần khởi động (`:291`) |
| Tên tham số | `--warmup-runs`, `--runs` | `--warmup`, `--iterations` |
| Ghi report | File tạm rồi rename/hard link, cần `--overwrite` (`:183`) | `fs::write` ghi đè thẳng (`:358`) |
| Lỗi | `BenchmarkErrorCategory`, report lỗi chỉ có mã lỗi | `anyhow`, in cả đường dẫn WAV (`:341`) |
| Tham số sai | Thoát 1, không in gì (`:50`) | In usage |
| Test | 4 test ghi file | Không có |

Ngoài ra:

1. **`summarize` (`benchmark/stats.rs:13`) panic khi không có mẫu** (`v[0]`), và luôn trả p95, p99. ADR 0047 nói p95 chỉ có khi có ≥ 20 mẫu. Với 5 lần đo, p95 và p99 chính là max.
2. **Lỗi khởi động bị báo sai:** khi một lần khởi động lỗi và `reset()` cũng lỗi, `run_tts_benchmark` báo `worker_reset` thay vì `warmup` (`benchmark/provider/tts.rs:21-25`).
3. **File tạm bị bỏ lại** khi `hard_link` hoặc `rename` lỗi (`bin/provider-bench.rs:210-215`).
4. **ADR 0047 đã cũ:** vẫn ghi "V1 chỉ có TTS" và vẫn yêu cầu `comparison_qualified`, trường đã bị xoá ở commit `626d1cc3`.

Hệ quả: đổi một quy tắc chung (thống kê, bảo mật report, cách ghi file) phải sửa ở hai binary, và phần lớn logic không test được vì nằm trong `main`.

## Solution

Module `benchmark` có interface ba phần (ADR 0159, quyết định 1):

```rust
pub fn prepare(
    target: Target,
    config_path: &Path,
    workload: Workload,
    registry: &ProviderAdapterRegistry,
) -> Result<PreparedBenchmark, BenchmarkErrorCategory>;

impl PreparedBenchmark {
    pub async fn run(self, policy: RunPolicy) -> Result<Report, BenchmarkErrorCategory>;
}

impl ReportSink {
    pub fn new(output: Option<PathBuf>, overwrite: bool) -> Self;
    pub fn publish(&self, report: &impl Serialize) -> Result<(), BenchmarkErrorCategory>;
    pub fn publish_failure(&self, category: BenchmarkErrorCategory);
}
```

Năm target là adapter của trait nội bộ `Probe`. Binary `provider-bench` chỉ còn: đọc tham số → `Workload` → `prepare` → `run` → `ReportSink` → in tóm tắt. `provider-bench-av` bị xoá.

## User Stories

1. As a nhà phát triển provider, I want đo ASR, VAD, LLM và TTS bằng cùng một lệnh và cùng tên tham số, so that tôi không phải nhớ hai CLI.
2. As a nhà phát triển provider, I want benchmark ASR và VAD tự tải model còn thiếu và báo thời gian tải, so that lần chạy đầu trên máy mới không lỗi và số đo lúc khởi tạo so được giữa các loại.
3. As a người đọc report, I want một schema JSON chung với phần `metrics` riêng cho từng target, so that tôi viết một bộ đọc cho mọi report.
4. As a người đọc report, I want p95 và p99 chỉ xuất hiện khi đủ mẫu, so that tôi không nhầm max với p95.
5. As a người chia sẻ report, I want mọi report (cả ASR, VAD, LLM) không chứa đường dẫn, text hay secret, so that tôi gửi report đi mà không cần sửa tay.
6. As a người chạy benchmark, I want tham số sai thì thấy usage, so that không phải đọc code.
7. As a nhà phát triển, I want test được toàn bộ đường đo bằng adapter giả, so that không cần model thật để kiểm tra vòng đo, thống kê và report.
8. As a người review, I want mỗi bước là một commit có test qua, so that có thể dừng hoặc revert từng bước.

## Implementation Decisions

### Bố cục file

```
benchmark/
  mod.rs        interface: prepare, PreparedBenchmark, Target, RunPolicy, Report, ReportSink, re-export
  prepare.rs    đọc config, chọn provider mặc định, prepare_models, dựng provider, mở worker
  run.rs        vòng đo chung trên Probe
  probe/        mod.rs (trait Probe), tts.rs, asr.rs, vad.rs, llm.rs
  workload.rs   Workload: builtin TTS + đọc file JSON/WAV
  stats.rs      summarize
  report.rs     Report, ColdMetrics, TargetMetrics, MetricSummary
  sink.rs       ReportSink
  error.rs      BenchmarkErrorCategory
```

`benchmark/provider/` bị thay bởi `benchmark/probe/`.

### `Target`

```rust
pub enum Target {
    TtsProvider,
    TtsDelivery,
    Asr { feed: AsrFeedMode },
    Vad,
    Llm,
}
```

`Target::config_target()` trả `config::BenchmarkTarget` tương ứng để gọi `AppConfig::load_for_benchmark`. Caller không gọi hàm này; `prepare` gọi.

### `Probe` (seam nội bộ)

```rust
#[async_trait]
pub(super) trait Probe: Send {
    type Sample: Serialize + Send;
    /// Một lần chạy trên một item của workload. Đã gồm kiểm tra kết quả hợp lệ.
    async fn run_once(&mut self, item: &WorkloadItem) -> Result<Self::Sample, BenchmarkErrorCategory>;
    /// Đưa provider về trạng thái sạch sau mỗi lần chạy. TTS gọi `TtsWorker::reset`; target khác no-op
    /// vì mỗi lần chạy mở session mới.
    fn reset(&mut self) -> Result<(), BenchmarkErrorCategory>;
    fn summarize(samples: &[Self::Sample]) -> TargetMetrics;
}
```

- Ranh giới đo bên trong `run_once` chép nguyên từ runner hiện tại. Không đổi điểm bắt đầu hay kết thúc của số đo nào.
- Adapter blocking (TTS, ASR, VAD) chạy thẳng trong `run_once`, không qua `spawn_blocking`. Process benchmark không làm việc gì khác, và một lần nhảy thread sẽ cộng nhiễu vào số đo. Binary dùng runtime `current_thread`.
- Kiểm tra kết quả hợp lệ chuyển vào adapter: TTS kiểm tra PCM, ASR kiểm tra text cuối không rỗng, VAD kiểm tra timeline, LLM kiểm tra có `ttft_ms`.

### Vòng đo (`run.rs`)

```
for _ in 0..warmup_runs { for item in items { r = run_once(item); reset()?; r.map_err(→ Warmup)?; } }
for _ in 0..runs        { for item in items { r = run_once(item); reset()?; samples.push((item.id, r?)); } }
```

- Lỗi của lần chạy được ưu tiên hơn lỗi `reset`: nếu cả hai lỗi thì báo lỗi của lần chạy. Đây là sửa lỗi 2 ở Problem Statement.
- `RunPolicy::new(warmup_runs, runs)` trả lỗi `Config` khi `runs == 0`. Mặc định `RunPolicy::default()` là 1 và 5. CLI không lặp lại các giá trị này: nó bắt đầu từ `RunPolicy::default()` và dựng policy cuối cùng bằng `RunPolicy::new`, nên `--runs 0` bị từ chối ở bước parse (exit 2).

### `Workload`

- `Workload::builtin_tts()` đọc `benchmarks/performance_tester/workloads/tts-vi-v1.json` qua `include_str!`. File mới này chứa đúng text của `TTS_WORKLOAD` hiện tại, nên `workload_version` vẫn là `tts-vi-v1`.
- `Workload::load(target, path)` đọc JSON `schema_version = 1`. ASR và VAD đọc WAV từ đường dẫn tương đối với file workload, kiểm tra PCM16 mono 16 kHz và chia hết cho khung (960 mẫu cho ASR, 512 cho VAD). LLM đọc `messages`.
- Mọi lỗi là `BenchmarkErrorCategory::Workload`, không mang đường dẫn.
- `prepare` trả `Config` khi loại đầu vào của workload không khớp target (`Workload::matches_target`): TTS chỉ nhận workload builtin, ASR/VAD/LLM chỉ nhận workload cùng loại. `Workload::load` với target TTS trả `Workload`.
- Id và version của workload phải qua kiểm tra mẫu credential; id không an toàn được đổi thành `~item-NNNN` để không lọt vào report.

### `prepare`

1. Đọc config theo `config_path` bằng `AppConfig::load_for_benchmark(path, target.config_target())`. Lỗi là `Config`.
2. Lấy instance mặc định của loại provider (`provider_defaults.<kind>`) và factory qua `registry`. Thiếu instance mặc định là `Config`, không panic.
3. TTS: dựng `TtsSelection` như `bin/provider-bench.rs:94-118`, giữ `model_identity`.
4. `prepare_models(factory.adapter())` cho mọi target, đo `model_preparation_ms`. Lỗi là `ModelPreparation`.
5. Dựng provider, đo `provider_build_and_readiness_ms`. ASR dùng `max_utterance_ms * 16` như hiện tại; LLM dùng `ProviderBuildContext::isolated()` như hiện tại. Lỗi là `ProviderBuild`.
6. TTS mở worker, đo `worker_open_ms`.

Thứ tự tìm `config_path` (`--config` → `VELA_CONFIG` → `config.toml`) nằm ở CLI, vì nó là quy ước dòng lệnh. Module chỉ nhận path.

### `Report` (schema v2)

```json
{
  "schema_version": 2,
  "status": "passed",
  "target": "tts_delivery",
  "workload_version": "tts-vi-v1",
  "adapter": "…",
  "model_identity": "…",
  "warmup_runs": 1,
  "runs": 5,
  "cold": { "model_preparation_ms": 0.4, "provider_build_and_readiness_ms": 812.0, "worker_open_ms": 3.1 },
  "metrics": { "processing_ms": { … }, "rtf": { … }, "first_packet_ms": { … }, "…": { … } },
  "samples": [ { "item": "tts-vi-v1", "processing_ms": 210.0, "…": "…" } ],
  "overall_elapsed_ms": 2104.0
}
```

- `target` dùng snake_case: `tts_provider`, `tts_delivery`, `asr`, `vad`, `llm`. ASR thêm `feed` trong `metrics`.
- `TargetMetrics` là enum có một biến thể cho mỗi target, serialize `untagged`. Tên trường bên trong giữ đúng tên trong các struct `*BenchmarkResult` hiện tại.
- `cold.worker_open_ms` chỉ có ở TTS. `model_identity` bỏ qua khi `None`.
- Mọi trường `Option<MetricSummary>` có `skip_serializing_if`, nên metric không có mẫu bị bỏ khỏi JSON thay vì ghi `null`. Các metric bắt buộc (`processing_ms`, `rtf`, `total_ms`...) vẫn là `Option` ở kiểu Rust, nhưng luôn `Some` vì vòng đo bảo đảm `runs >= 1` và workload không rỗng.
- Report có thêm các metric so với struct cũ (TTS: `pcm_chunks`, `provider_samples`, `provider_audio_duration_ms`, `packet_count`, `opus_bytes`, `delivery_audio_duration_ms`; ASR: `audio_duration_ms`, `partial_count`, `final_text_chars`) và `model_identity` cho LLM. Đây là phần mở rộng có chủ đích của schema v2; tên các trường cũ không đổi.
- `REPORT_SCHEMA_VERSION` là hằng số duy nhất cho cả report thành công và report lỗi. Lỗi serialize mẫu được tính là `output_io`, không phải `inference`.
- Report lỗi: `{"schema_version": 2, "status": "failed", "target": "…", "error_category": "…"}`.

### `MetricSummary` và `summarize`

```rust
pub fn summarize(values: impl Iterator<Item = f64>) -> Option<MetricSummary>;
```

- Trả `None` khi rỗng.
- `p95: Option<f64>` chỉ `Some` khi `sample_count >= 20`; `p99: Option<f64>` chỉ `Some` khi `>= 100`. Cả hai `skip_serializing_if = "Option::is_none"`.
- Giữ cách tính percentile hiện tại (nearest-rank). Giữ cả `p50` (nearest-rank) và `median` (trung bình hai giá trị giữa khi số mẫu chẵn), vì hai trường này khác nhau khi số mẫu chẵn.

### `BenchmarkErrorCategory`

Giữ mọi chuỗi hiện có. Thêm:

| Biến thể | Chuỗi | Khi nào |
|---|---|---|
| `Workload` | `workload` | Không đọc được hoặc workload không hợp lệ |
| `SessionOpen` | `session_open` | ASR/VAD `open()` lỗi |
| `Inference` | `inference` | ASR `push_pcm`/`finish`, VAD `push`/`close`, LLM `stream` lỗi |
| `Qualification` | `qualification` | Kết quả chạy xong nhưng không hợp lệ (ASR text rỗng, VAD timeline sai, LLM không có text) |

TTS giữ `synthesis` và `invalid_pcm`.

### `ReportSink`

Chuyển nguyên `write_json_value` (`bin/provider-bench.rs:183`) vào `sink.rs`, rồi sửa:

- Xoá file tạm khi `hard_link`, `rename` hoặc ghi lỗi.
- Không có `--output` thì `publish` không ghi gì (stdout do CLI in).
- `publish_failure` bỏ qua lỗi ghi, vì đang ở đường lỗi rồi. Không ghi khi lỗi gốc là `OutputIo`.

### CLI `provider-bench`

```
provider-bench tts provider|delivery [--config P] [--warmup-runs N] [--runs N] [--output P] [--overwrite]
provider-bench asr --workload P [--feed burst|realtime] [chung]
provider-bench vad --workload P [chung]
provider-bench llm --workload P [chung]
```

- Tham số sai: in usage ra stderr, thoát mã 2.
- Benchmark lỗi: in `PROVIDER BENCHMARK: FAIL (<category>)` ra stderr, ghi report lỗi nếu có `--output`, thoát mã 1.
- Thành công: in `PROVIDER BENCHMARK: PASS`, target, `workload_version`, số lần đo, và median của 2 số đo chính của target. Không in JSON ra stdout.
- Giữ `[[bin]] provider-bench` trong `Cargo.toml`. Xoá `bin/provider-bench-av.rs`.

### `provider-runtime-bench`

Thêm `--output P` và `--overwrite`, ghi qua `ReportSink`. Không có `--output` thì vẫn in JSON ra stdout như hiện tại. Schema riêng của nó (`schema_version: 2`) không đổi.

### Phương án đã cân nhắc và loại

Xem mục Considered Options của ADR 0159.

### Thứ tự và ranh giới commit

Mỗi ticket là một commit qua test. Ticket 01 và 02 độc lập. Ticket 03 cần 01. Ticket 04 cần 02 và 03. Ticket 05 cần 04. Ticket 06 cần 02. Ticket 07 cần 05.

## Testing Decisions

- **Test ở interface, không test xuyên qua interface.** Test mới đi qua `run` (bằng `Probe` giả, test trong crate) và qua `prepare` + `run` (bằng adapter `qualification_*`, test tích hợp `tests/provider_benchmark.rs` chạy với `--features qualification-providers`). Khẳng định trên `Report` trả về và file report, không trên trạng thái bên trong.
- **Thay chứ không chồng:** khi test ở interface đã phủ một hành vi, xoá test runner lẻ tương ứng trong `benchmark/tests.rs`. Test của ranh giới đo TTS delivery (`delivery_excludes_warmup_and_reports_canonical_packets`, `kokoro_24khz_delivery_measures_real_duration_and_canonical_packets`) viết lại ở interface `run`, không mất khẳng định nào.
- **Test của `ReportSink`** chuyển từ `bin/provider-bench.rs` sang `sink.rs`, thêm trường hợp dọn file tạm.
- **Binary** chỉ còn test phần đọc tham số: mỗi target đọc đúng, tham số sai trả lỗi usage.
- Chạy qua `scripts/agent-test.sh`: `targeted benchmark vela-server`, rồi `run -- cargo test --quiet -p vela-server --features qualification-providers --test provider_benchmark`, rồi `run -- cargo test --quiet -p vela-server --bin provider-bench`.
- Benchmark với model thật vẫn là kiểm tra thủ công riêng, ngoài bộ test.

## Out of Scope

- Đổi ranh giới đo của bất kỳ target nào.
- Benchmark nhiều provider trong một lần chạy, hoặc liệt kê Provider Registry.
- Đổi cách `provider-runtime-bench` đo RAM.
- Benchmark Speaker.
- So sánh report giữa các lần chạy, hoặc lưu lịch sử.

## Further Notes

- `scripts/prune-target-artifacts.py` giữ `provider_bench_av` trong `_PROJECT_ARTIFACTS` để vẫn dọn được binary cũ đã build trong `target/`.
- Trước ticket 04, kiểm tra `AppConfig::load_for_benchmark` nhận được config chỉ khai báo adapter `qualification_*`. Nếu `validate_providers` từ chối, ghi lại trong Comments của ticket 04 và dừng để hỏi.

## Tickets

1. [01 — `summarize` an toàn và quy tắc p95/p99](issues/01-summarize-percentile-rule.md)
2. [02 — `ReportSink` dùng chung](issues/02-report-sink.md)
3. [03 — Trait `Probe` và vòng đo chung](issues/03-probe-and-run-loop.md)
4. [04 — `prepare` và `Report` schema v2](issues/04-prepare-and-report-v2.md)
5. [05 — Gộp CLI vào `provider-bench`](issues/05-single-cli.md)
6. [06 — `provider-runtime-bench` ghi qua `ReportSink`](issues/06-runtime-bench-report-sink.md)
7. [07 — Cập nhật tài liệu và chấp nhận ADR 0159](issues/07-docs-and-adr.md)


## Implementation summary

- 2026-11-22: All seven tickets resolved on `feat/provider-benchmark-module`; each ticket was merged on the integration branch and updated in its issue file. Final code review is the remaining validation step.

## Review follow-up (2026-11-22)

Đã sửa sau code review:

- `skip_serializing_if` cho mọi metric tùy chọn; hằng số `REPORT_SCHEMA_VERSION`.
- Một nguồn duy nhất cho run policy (CLI dùng `RunPolicy`); `ParsedTarget` bị xóa, CLI parse thẳng ra `Target` và dùng `Target::is_tts()`.
- `Workload::matches_target` thay cờ `builtin_tts`, chặn workload ASR chạy với target VAD.
- Bỏ index `instances[...]` có thể panic; gộp hai hàm `*_model_identity` thành `optional_identity`; gộp bốn nhánh chạy thành `run_probe`.
- `provider-runtime-bench --output` không còn nuốt flag kế tiếp làm đường dẫn.
- Thêm test: p99 vắng và median/p50 với 20 mẫu, `--output --overwrite`, policy mặc định của CLI.

Chấp nhận có chủ đích, chưa đổi:

- `benchmark/provider/` vẫn còn: đó là tầng chạy một lần cho từng provider, `probe/` chỉ là adapter vào `Probe`. Gộp hẳn là việc dọn dẹp riêng.
- `mod.rs` còn export `summarize`, `TTS_WORKLOAD_VERSION`, các `*RunMetrics` và `TtsBenchmarkMode` vì test tích hợp và CLI dùng chúng.
- VAD `frame_latency_us` gộp mọi khung của mọi lần chạy làm mẫu, nên p95/p99 xuất hiện sớm; mỗi mẫu vẫn mang mảng `frame_latencies_us`. Hành vi này có từ trước nhánh này; thu gọn mảng là thay đổi schema riêng.
- Còn lặp ở `prepare.rs` giữa bốn nhánh `match target` (mỗi nhánh dùng factory và kiểu cấu hình khác nhau).
