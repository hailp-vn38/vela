# Provider Runtime Manager tự học bộ nhớ

Status: needs-triage

Quyết định kiến trúc: [ADR 0165](../../docs/adr/0165-adaptive-provider-runtime-memory-admission.md), sửa một phần [ADR 0071](../../docs/adr/0071-versioned-provider-runtime-manager.md). ADR 0165 đang ở trạng thái Đề xuất. Chuyển ADR sang Chấp nhận và spec này sang `ready-for-agent` trước khi bắt đầu issue 01.

## Problem Statement

Muốn bật Provider Runtime Manager, người vận hành phải khai báo `[provider_runtime.estimated_peak_bytes]` cho mọi adapter, kể cả client từ xa. Mỗi con số được đo tay bằng `provider-runtime-bench`, cộng biên rồi chép vào config. Thiếu một adapter là adapter đó trả `RuntimeError::Configuration` và không nạp được. Đổi model, thread hay số worker thì số đo cũ thành sai, nhưng không có gì phát hiện.

Admission chỉ so estimate với `max_resident_bytes` cố định. Manager không biết RAM thật còn bao nhiêu, nên vẫn có thể admit khi máy sắp OOM.

## Solution

Manager tự lo phần bộ nhớ:

- Ngân sách lấy từ OS.
- Admission xét thêm RAM đang trống thật.
- Estimate lấy từ override trong config, rồi giá trị đã học, rồi giá trị mặc định khai báo trong code.
- Mỗi lần build adapter local, manager đo phần RSS tăng thêm và lưu lại theo dấu vân tay.
- Một task nền evict runtime idle khi RAM thấp.

Bảng `estimated_peak_bytes` và `max_resident_bytes` trở thành tùy chọn. Config cũ vẫn chạy.

## Mục tiêu

- Bật `[provider_runtime]` mà không cần `estimated_peak_bytes` hay `max_resident_bytes`.
- Mọi adapter đã compile đều có estimate, dù không có dòng nào trong config.
- Admission từ chối bằng `MemoryPressure` khi RAM trống thật không đủ, kể cả khi sổ sách còn chỗ.
- Estimate của adapter local tiến dần tới số đo thật trên host đang chạy và còn giữ qua restart.
- Đổi model, thread hoặc số worker thì không dùng số đã học cũ nữa.
- RAM xuống dưới ngưỡng thì runtime idle bị unload trước khi OS phải kill process.

## Không thuộc mục tiêu

- Đo peak của từng request inference sau khi runtime đã Ready. Chỉ đo trong cửa sổ build, gồm cả warmup.
- Dùng `VmHWM` và `/proc/self/clear_refs` trên Linux. ADR 0165 mục 4 cho phép, nhưng spec này lấy mẫu RSS trên mọi OS để chỉ có một đường code. `VmHWM` để làm sau nếu số lấy mẫu bỏ sót peak.
- Sửa estimate của runtime đang Ready, hay hủy runtime vì nó vượt estimate.
- Giới hạn bộ nhớ của process con hoặc worker ngoài process (plugin, sidecar G2P).
- Sửa `provider-runtime-bench`. Bench vẫn chạy như hiện tại.
- UI Admin cho giá trị đã học. Chỉ thêm trường vào `RuntimeAccounting` và metrics.
- Hỗ trợ Windows. Probe trả "không rõ" và manager dùng ngân sách dự phòng (xem M1).

## Invariant phải giữ

Giữ mọi quy tắc accounting của ADR 0071: reservation giữ tới khi có unload acknowledgement, quarantine giữ reservation, singleflight theo version, shared resource dùng chung một reservation. Mỗi invariant dưới đây có ít nhất một test tên theo mã, ví dụ `m3_learned_estimate_only_grows`.

- **M1** Probe không đọc được thông tin từ OS thì manager vẫn chạy: ngân sách lấy `max_resident_bytes` trong config, không có thì 8 GiB. Điều kiện RAM thật (M2) và task evict (M6) bị bỏ qua. Lần đầu xảy ra thì log `warn` một lần.
- **M2** Admission chỉ đọc metadata. `acquire_version_until` không nạp model, không truy vấn DB, không chặn quá vài ms. Probe được đọc **trước** khi lấy lock của registry.
- **M3** Giá trị đã học chỉ tăng. Lưu `max(cũ, mới)`.
- **M4** Estimate của một runtime đã admit không đổi cho tới khi unload. Giá trị học được chỉ áp dụng cho lần admission sau. `reserved_bytes` luôn bằng tổng `bytes` của các entry, như hiện tại.
- **M5** Lưu giá trị đã học lỗi thì build vẫn thành công. Chỉ log `warn`, không retry.
- **M6** Task evict không unload runtime đang có lease, đang có waiter, hoặc đang được retain mà còn healthy. Nó đi qua đúng `begin_drains` và `finish_drain` hiện có.
- **M7** Override trong config luôn thắng giá trị đã học và giá trị mặc định.
- **M8** Build của một dấu vân tay chưa có giá trị đã học thì chạy một mình: không có build nào khác chạy song song trong cửa sổ đo.
- **M9** Không đo, không học với adapter không có `LocalAdapterRegistration` (client từ xa).

## Quyết định đã chốt

### Hằng số (trong code, không thêm config)

| Tên | Giá trị | Dùng ở |
| --- | --- | --- |
| `BUDGET_FRACTION` | 0.6 | Ngân sách = giới hạn × 0.6 |
| `FALLBACK_BUDGET_BYTES` | 8 GiB | M1 |
| `PRESSURE_FLOOR_BYTES` | 512 MiB | Điều kiện RAM thật, ngưỡng evict |
| `LEARN_MARGIN` | 1.3 | Biên khi học |
| `RSS_SAMPLE_INTERVAL` | 20 ms | Lấy mẫu RSS khi build |
| `PRESSURE_CHECK_INTERVAL` | 5 s | Task evict |
| `REMOTE_DEFAULT_BYTES` | 64 MiB | Adapter không có `local` |

Các số này lấy từ ADR 0165. Đổi số thì sửa cả ADR.

### Ngân sách

`budget = min(config.max_resident_bytes nếu có, limit × BUDGET_FRACTION)`. `limit` là `memory.max` của cgroup v2 nếu hữu hạn, nếu không thì tổng RAM vật lý. Ngân sách tính một lần khi tạo manager.

### Điều kiện RAM thật

Thêm vào điều kiện hiện có ở `acquire_version_until`:

```
bytes + PRESSURE_FLOOR_BYTES + pending_build_bytes ≤ available_now
```

`pending_build_bytes` là tổng `bytes` của các entry owner đang `Queued` hoặc `Loading`. Các entry này đã giữ chỗ trong sổ nhưng chưa chiếm RAM thật, nên OS chưa thấy.

### Thứ tự estimate

1. `config.provider_runtime.estimated_peak_bytes[adapter]`.
2. Giá trị đã học theo dấu vân tay.
3. Giá trị mặc định: `LocalAdapterRegistration::default_peak_bytes_per_replica × physical_capacity`, hoặc `REMOTE_DEFAULT_BYTES` với adapter không có `local`.

### Dấu vân tay

Chuỗi hex SHA-256 của `adapter`, `model_identity`, model đã chọn (nếu `preserve_model_selection`), số thread ONNX (`runtime.onnx.threads_for`), `physical_capacity`, và `shared_pool_threads` nếu adapter chạy trên pool chung. Không chứa đường dẫn hay secret.

## Implementation Decisions

### `MemoryProbe` (`services/provider/runtime/memory.rs`, mới)

```rust
pub trait MemoryProbe: Send + Sync {
    /// Giới hạn bộ nhớ của process: cgroup `memory.max` hoặc RAM vật lý. None khi không đọc được.
    fn limit_bytes(&self) -> Option<u64>;
    /// RAM còn dùng được lúc này. None khi không đọc được.
    fn available_bytes(&self) -> Option<u64>;
    /// RSS của chính process. None khi không đọc được.
    fn process_rss_bytes(&self) -> Option<u64>;
}
```

- `OsMemoryProbe`:
  - Linux: `/sys/fs/cgroup/memory.max` và `memory.current` nếu có, nếu không thì `/proc/meminfo` (`MemTotal`, `MemAvailable`). RSS lấy từ `/proc/self/statm`.
  - macOS: `sysinfo` (`total_memory`, `available_memory`, `Process::memory`). Cần thêm feature `process` của `sysinfo` nếu chưa có.
- `FixedMemoryProbe` cho test: giá trị đặt được và đổi được giữa chừng.
- `ProviderRuntimeManager::new` nhận thêm `Arc<dyn MemoryProbe>`. Startup truyền `OsMemoryProbe`, test truyền `FixedMemoryProbe`.

### `RuntimeMaterializer`

Thay `estimated_peak_bytes` bằng:

```rust
fn memory_profile(&self, snapshot: &DesiredProvider) -> Result<MemoryProfile, RuntimeError>;

pub struct MemoryProfile {
    /// Override từ config, thắng mọi nguồn khác.
    pub configured_bytes: Option<u64>,
    /// None với adapter không được đo (M9).
    pub fingerprint: Option<String>,
    pub default_bytes: u64,
}
```

`FactoryMaterializer` giữ các kiểm tra hiện có (adapter local phải thuộc bộ cấu hình triển khai, thread trong khoảng `1..=128`), nhưng không còn trả `Configuration` khi thiếu dòng trong config. Các harness test đang implement `estimated_peak_bytes` chuyển sang `memory_profile` với `configured_bytes: Some(...)`. Như vậy hành vi trong test giữ nguyên.

### `EstimateStore`

```rust
pub trait EstimateStore: Send + Sync {
    fn load_all(&self) -> Vec<(String, u64)>;
    fn record(&self, fingerprint: &str, adapter: &str, peak_bytes: u64) -> Result<(), StoreError>;
}
```

- Manager đọc `load_all` một lần khi khởi tạo vào một `HashMap` trong bộ nhớ. `acquire` chỉ đọc map này (M2).
- `record` chạy trên thread `provider-load` sau `complete`, ngoài lock của registry.
- `DatabaseEstimateStore` dùng bảng ở dưới. `MemoryEstimateStore` dùng khi không có database và trong test.

### Bảng (migration `0149_provider_runtime_memory_estimates.sql`)

```sql
CREATE TABLE provider_runtime_memory_estimates (
    fingerprint TEXT PRIMARY KEY NOT NULL,
    adapter TEXT NOT NULL,
    peak_bytes INTEGER NOT NULL CHECK (peak_bytes > 0),
    samples INTEGER NOT NULL DEFAULT 1,
    updated_at TEXT NOT NULL
);
```

Upsert: `peak_bytes = max(peak_bytes, excluded.peak_bytes)`, `samples = samples + 1`. Lấy số migration kế tiếp lúc làm, nếu 0149 đã có người dùng.

### Đo khi build (`registry.rs`, closure trong thread `provider-load`)

- Trước `prepare_artifacts`: đọc `rss_before`, rồi chạy một thread lấy mẫu mỗi `RSS_SAMPLE_INTERVAL` và giữ giá trị lớn nhất.
- Sau khi `build` hoặc `build_draft` trả về: dừng thread lấy mẫu, đọc thêm một mẫu cuối.
- Chỉ học khi build thành công, có `fingerprint`, và đọc được cả hai số RSS.
- `learned = ceil_mib((peak − rss_before) × LEARN_MARGIN)`. Nếu `peak ≤ rss_before` thì không học.
- Nếu `learned > bytes` đã giữ chỗ thì log `warn` (adapter, reserved, measured) và tăng `RuntimeCounter::EstimateExceeded`.
- M8: dấu vân tay chưa có giá trị đã học thì build lấy toàn bộ permit của `loads` (`acquire_many_owned(max_parallel_loads)`) thay vì một permit.

### Task evict (`lifecycle.rs`)

- Một task riêng, chu kỳ `PRESSURE_CHECK_INTERVAL`, dừng theo `stopping` như task `evict_expired`.
- Khi `available < PRESSURE_FLOOR_BYTES`: gọi `drain_idle_until(deadline, false, Some(1))`, đọc lại probe, lặp tới khi `available ≥ 2 × PRESSURE_FLOOR_BYTES` hoặc không còn gì drain.
- Mỗi lần drain vì RAM thấp thì tăng `RuntimeCounter::PressureEviction`.

### Config và validation

- `ProviderRuntimeConfig.estimated_peak_bytes`: `#[serde(default)]`. Bảng rỗng là hợp lệ.
- `RuntimeLimits.max_resident_bytes`: chuyển thành `Option<u64>`, `#[serde(default)]`. Nếu có thì phải `> 0`.
- Mỗi giá trị trong bảng vẫn phải `> 0`. So với `max_resident_bytes` chỉ khi `max_resident_bytes` có mặt. Giữ giới hạn 64 dòng.
- Sửa comment "no fabricated default for native resident memory" theo ADR 0165.

### Quan sát

`RuntimeAccounting` thêm `budget_bytes`, `available_bytes: Option<u64>`, `learned_estimates: usize`. Counter mới: `EstimateExceeded`, `PressureEviction`.

## Kiểm tra

- Dùng `scripts/agent-test.sh`. Chạy targeted trước (`targeted provider_runtime vela-server`), sau đó `package vela-server`.
- Test admission dùng `FixedMemoryProbe` và `MemoryEstimateStore`, không phụ thuộc máy chạy test.
- `OsMemoryProbe` có một test chỉ kiểm tra các giá trị đọc được là `Some` và hợp lý trên Linux và macOS. Không kiểm tra con số cụ thể.

## Tài liệu cần sửa

- `config.example.toml`: bảng `estimated_peak_bytes` thành ví dụ override, ghi rõ là tùy chọn.
- `docs/reference/configuration.md`, mục `[provider_runtime]`.
- `docs/development/extending.md` bước 5: khai báo `default_peak_bytes_per_replica` trong registration thay cho dòng config.
- `docs/providers/opencode-free.md`: bỏ dòng estimate bắt buộc.
