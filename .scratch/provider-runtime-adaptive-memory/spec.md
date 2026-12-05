# Provider Runtime Manager tự học bộ nhớ

Status: ready-for-agent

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
- Đổi model, revision của asset, thread hoặc số worker thì không dùng số đã học cũ nữa.
- RAM xuống dưới ngưỡng thì runtime idle bị unload trước khi OS phải kill process.

## Không thuộc mục tiêu

- Đo peak của từng request inference sau khi runtime đã Ready. Chỉ đo trong cửa sổ build, gồm cả warmup.
- Dùng `VmHWM` và `/proc/self/clear_refs` trên Linux. ADR 0165 mục 4 cho phép, nhưng spec này lấy mẫu RSS trên mọi OS để chỉ có một đường code. `VmHWM` để làm sau nếu số lấy mẫu bỏ sót peak.
- Sửa estimate của runtime đang Ready, hay hủy runtime vì nó vượt estimate.
- Giới hạn bộ nhớ của process con hoặc worker ngoài process (plugin, sidecar G2P).
- Sửa `provider-runtime-bench`. Bench vẫn chạy như hiện tại.
- UI Admin cho giá trị đã học. Chỉ thêm trường vào `RuntimeAccounting` và metrics.
- Đổi allocator của process (jemalloc, mimalloc) hay gọi `malloc_trim` sau unload.
- Hỗ trợ Windows. Probe trả "không rõ" và manager dùng ngân sách dự phòng (xem M1).

## Invariant phải giữ

Giữ mọi quy tắc accounting của ADR 0071: reservation giữ tới khi có unload acknowledgement, quarantine giữ reservation, singleflight theo version, shared resource dùng chung một reservation. Mỗi invariant dưới đây có ít nhất một test tên theo mã, ví dụ `m3_learned_estimate_only_grows`.

- **M1** Probe không đọc được thông tin từ OS thì manager vẫn chạy: ngân sách lấy `max_resident_bytes` trong config, không có thì 8 GiB. Điều kiện RAM thật (M2) và task evict (M6) bị bỏ qua. Lần đầu xảy ra thì log `warn` một lần.
- **M2** Admission chỉ đọc metadata. `acquire_version_until` không nạp model, không truy vấn DB, không chặn quá vài ms. Probe được đọc **trước** khi lấy lock của registry.
- **M3** Giá trị đã học chỉ tăng. Lưu `max(cũ, mới)`.
- **M4** Estimate của một runtime đã admit không đổi cho tới khi unload. Giá trị học được chỉ áp dụng cho lần admission sau. `reserved_bytes` luôn bằng tổng `bytes` của các entry, như hiện tại.
- **M5** Lưu giá trị đã học lỗi thì build vẫn thành công. Chỉ log `warn`, không retry.
- **M6** Task evict không unload runtime đang có lease, đang có waiter, hoặc đang được retain mà còn healthy. Nó đi qua đúng `begin_drains` và `finish_drain` hiện có. Mỗi chu kỳ dừng ngay khi một lần drain không làm `available` tăng, nên không bao giờ dọn sạch registry chỉ vì allocator giữ lại RAM.
- **M7** Override trong config luôn thắng giá trị đã học và giá trị mặc định.
- **M8** Build của một dấu vân tay chưa có giá trị đã học không chạy song song với build nào khác trong cửa sổ đo. M8 chỉ loại trừ build. Unload và inference trên runtime đang Ready vẫn có thể chạy song song và làm nhiễu số đo; biên `LEARN_MARGIN` và M3 chịu phần đó.
- **M9** Không đo, không học với adapter không có `LocalAdapterRegistration` (client từ xa).
- **M10** Không estimate nào làm một adapter bị `MemoryPressure` vĩnh viễn. Override hoặc giá trị mặc định lớn hơn `budget_bytes` trả `Configuration`. Giá trị đã học lớn hơn `budget_bytes` bị kẹp về `budget_bytes` khi dùng cho admission (giá trị lưu không đổi).
- **M11** `MemoryPressure` do thiếu RAM OS không kích hoạt evict trên đường acquire. Chỉ thiếu chỗ trong sổ sách mới gọi `evict_pressure_until` như hiện tại. Giải phóng RAM OS là việc của task evict (M6).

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

Khi tạo manager, mỗi override trong `estimated_peak_bytes` lớn hơn `budget_bytes` được log `warn` một lần (adapter, override, budget). Config vẫn hợp lệ, vì ngân sách phụ thuộc host chứ không phụ thuộc file config.

### Điều kiện RAM thật

Thêm vào điều kiện hiện có ở `acquire_version_until`:

```
bytes + PRESSURE_FLOOR_BYTES + pending_build_bytes ≤ available_now
```

`pending_build_bytes` là tổng `bytes` của các entry owner đang `Queued` hoặc `Loading`. Các entry này đã giữ chỗ trong sổ nhưng chưa chiếm hết RAM thật, nên OS chưa thấy. Entry đang `Loading` có thể đã chiếm một phần RAM và vì vậy bị tính hai lần. Cách này cố ý bảo thủ; đừng "sửa" nó.

Không thỏa điều kiện này thì `acquire_version_until` trả `Joined::OsMemoryShort` (biến thể mới của enum nội bộ `Joined`). `acquire_admitted` đổi nó thành `Err(RuntimeError::MemoryPressure)` ngay, không gọi `evict_pressure_until` (M11). Lý do: unload chưa chắc trả RAM về OS (allocator giữ lại trang nhớ), nên evict ở đây có thể dọn nhiều runtime mà admission vẫn thất bại. Caller vẫn thấy `MemoryPressure` như cũ; API công khai không đổi.

### Thứ tự estimate

1. `config.provider_runtime.estimated_peak_bytes[adapter]`.
2. Giá trị đã học theo dấu vân tay, kẹp về `budget_bytes` (M10).
3. Giá trị mặc định: `LocalAdapterRegistration::default_peak_bytes_per_replica × physical_capacity`, hoặc `REMOTE_DEFAULT_BYTES` với adapter không có `local`.

Giá trị chọn ở bước 1 hoặc 3 mà lớn hơn `budget_bytes` thì admission trả `Configuration` và log `warn` (adapter, bytes, budget), thay vì `MemoryPressure` (M10). Kẹp giá trị đã học thì log `warn` một lần cho mỗi dấu vân tay. Để bỏ một giá trị đã học bị sai, người vận hành đặt override trong config (M7) hoặc xóa dòng tương ứng trong bảng `provider_runtime_memory_estimates` rồi khởi động lại.

### Dấu vân tay

Chuỗi hex SHA-256 của:

- `adapter`;
- `model_identity`;
- `assets.revision()` của `LocalAdapterRegistration`, để đổi revision của model cũng đổi dấu vân tay;
- model đã chọn (nếu `preserve_model_selection`);
- số thread ONNX (`runtime.onnx.threads_for`);
- `physical_capacity`;
- `shared_pool_threads` nếu adapter chạy trên pool chung (`onnx_runtime_sessions`).

Không chứa đường dẫn hay secret.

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
  - Linux, cgroup v2: tìm cgroup của process từ dòng `0::<path>` trong `/proc/self/cgroup`, đọc dưới `/sys/fs/cgroup/<path>/`. Chỉ dùng nhánh này khi `memory.max` hữu hạn.
    - `limit = memory.max`.
    - `available = memory.max − (memory.current − inactive_file)`, với `inactive_file` lấy từ `memory.stat`. Trừ `inactive_file` vì `memory.current` tính cả page cache thu hồi được; đọc file model sẽ đẩy nó lên gần `memory.max`.
  - Linux, không có cgroup v2 hữu hạn: `/proc/meminfo` (`MemTotal`, `MemAvailable`).
  - RSS trên Linux lấy từ `/proc/self/statm`.
  - macOS: `sysinfo` (`total_memory`, `available_memory`, `Process::memory`). Workspace hiện bật `sysinfo` với `["system", "disk"]`; phải thêm feature `process`. `available_memory` trên macOS có thể thấp do memory compression. Người implement chạy thử trên máy dev và ghi số đo vào comment của issue 01 trước khi chốt.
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

`FactoryMaterializer` giữ các kiểm tra hiện có (adapter local phải thuộc bộ cấu hình triển khai, thread trong khoảng `1..=128`), nhưng không còn trả `Configuration` khi thiếu dòng trong config. 25 harness test đang implement `estimated_peak_bytes` chuyển sang `memory_profile` với `configured_bytes: Some(...)`. Như vậy hành vi trong test giữ nguyên.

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
- Chỉ học khi build thành công, có `fingerprint`, và đọc được cả hai số RSS. Nếu `peak ≤ rss_before` thì không học.
- `measured = ceil_mib(peak − rss_before)`, `learned = ceil_mib(measured × LEARN_MARGIN)`.
- Nếu `measured > bytes` đã giữ chỗ thì log `warn` (adapter, reserved, measured) và tăng `RuntimeCounter::EstimateExceeded`. So số đo thô, không nhân biên, để không cảnh báo khi số đo vẫn nằm trong reservation.
- Allocator có thể dùng lại vùng nhớ đã free mà chưa trả về OS, ví dụ sau khi một runtime khác vừa unload. Khi đó `peak − rss_before` thấp hơn thật. M3 giữ giá trị lớn nhất từng đo nên số thấp này không làm estimate giảm.
- M8: dấu vân tay chưa có giá trị đã học thì build giữ toàn bộ `max_parallel_loads` permit của `loads` trong cửa sổ đo. Đường thường lấy `acquire_many_owned(max_parallel_loads)`. Đường có `preclaimed_load` (build speculative) nhả permit đang giữ rồi lấy lại cả `max_parallel_loads` permit. Không giữ một permit trong lúc chờ phần còn lại, vì hai build speculative cùng làm vậy sẽ deadlock.

### Task evict (`lifecycle.rs`)

- Một task riêng, chu kỳ `PRESSURE_CHECK_INTERVAL`, dừng theo `stopping` như task `evict_expired`.
- Khi `available < PRESSURE_FLOOR_BYTES`: gọi `drain_idle_until(deadline, false, Some(1))`, đọc lại probe, lặp lại. Dừng chu kỳ khi gặp điều kiện đầu tiên trong các điều kiện sau:
  - `available ≥ 2 × PRESSURE_FLOOR_BYTES`;
  - drain trả `Ok(0)`;
  - drain trả `Err` (`Quarantined` hoặc `Timeout`). Log `warn` và chờ chu kỳ sau;
  - `available` sau drain không lớn hơn trước drain. Allocator chưa trả RAM về OS, nên evict thêm chỉ mất runtime mà không được RAM (M6).
- Mỗi runtime drain được vì RAM thấp thì tăng `RuntimeCounter::PressureEviction`.
- Thứ tự giữ nguyên như `begin_drains`: runtime healthy idle lâu nhất trước, quarantined sau. Runtime quarantined trong danh sách này đã Ready và có `unload_ready`, nên drain chúng cũng trả RAM. Không đổi thứ tự, để task evict và `evict_expired` đi chung một đường.

### Config và validation

- `ProviderRuntimeConfig.estimated_peak_bytes`: `#[serde(default)]`. Bảng rỗng là hợp lệ.
- `RuntimeLimits.max_resident_bytes`: chuyển thành `Option<u64>`, `#[serde(default)]`. Nếu có thì phải `> 0`.
- Mỗi giá trị trong bảng vẫn phải `> 0`. So với `max_resident_bytes` chỉ khi `max_resident_bytes` có mặt. So với ngân sách tính từ OS chỉ xảy ra lúc chạy (xem [Ngân sách](#ngân-sách) và M10). Giữ giới hạn 64 dòng.
- Sửa comment "no fabricated default for native resident memory" theo ADR 0165.

### Quan sát

`RuntimeAccounting` thêm `budget_bytes`, `available_bytes: Option<u64>`, `learned_estimates: usize`. Counter mới: `EstimateExceeded`, `PressureEviction`.

## Kiểm tra

- Dùng `scripts/agent-test.sh`. Chạy targeted trước (`targeted provider_runtime vela-server`), sau đó `package vela-server`.
- Test admission dùng `FixedMemoryProbe` và `MemoryEstimateStore`, không phụ thuộc máy chạy test.
- `OsMemoryProbe` có một test chỉ kiểm tra các giá trị đọc được là `Some` và hợp lý trên Linux và macOS. Không kiểm tra con số cụ thể.
- Phần đọc cgroup tách thành hàm nhận nội dung file (`memory.max`, `memory.current`, `memory.stat`, `/proc/self/cgroup`) để test bằng chuỗi cố định, không cần container.

## Tài liệu cần sửa

- `config.example.toml`: bảng `estimated_peak_bytes` thành ví dụ override, ghi rõ là tùy chọn.
- `docs/reference/configuration.md`, mục `[provider_runtime]`. Ghi cách bỏ một giá trị đã học bị sai (M10).
- `docs/development/extending.md` bước 5: khai báo `default_peak_bytes_per_replica` trong registration thay cho dòng config.
- `docs/providers/opencode-free.md`: bỏ dòng estimate bắt buộc.
