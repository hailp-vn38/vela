# ADR 0165 — Provider Runtime Manager tự học bộ nhớ, không cần bảng estimate trong config

Status: Chấp nhận, 2026-12-04. Sửa đổi 2026-12-22 (mục 2, 3, 4, 8).
Amends: [ADR 0071](0071-versioned-provider-runtime-manager.md), chỉ ở cách manager có con số memory reservation và quyết định admission theo bộ nhớ. Singleflight, quota, drain, quarantine và shutdown của 0071 giữ nguyên.

## Context

Manager giữ chỗ bộ nhớ cho mỗi runtime trước khi build. Con số giữ chỗ hiện lấy từ `[provider_runtime.estimated_peak_bytes]`, tra theo tên adapter ([factory/mod.rs](../../crates/vela-server/src/services/provider/runtime/factory/mod.rs)). Admission chỉ so con số này với `max_resident_bytes - reserved_bytes` ([registry.rs](../../crates/vela-server/src/services/provider/runtime/registry.rs)). `ProviderRuntimeConfig` cố ý không có giá trị mặc định: "no fabricated default for native resident memory".

Cách này có bốn vấn đề:

- **Người vận hành phải đo tay.** Phải chạy `provider-runtime-bench` cho từng adapter trên host triển khai, tự cộng biên an toàn rồi chép số vào config. Đổi model revision, số thread hay số worker thì phải đo lại, nhưng không có gì nhắc việc đó.
- **Thiếu một adapter là adapter đó không nạp được.** Factory trả `RuntimeError::Configuration`, kể cả với client từ xa chỉ cần vài chục MiB.
- **Ngân sách không biết RAM thật.** `max_resident_bytes` là một hằng số (mẫu là 8 GiB). Admission không thấy RAM mà phần khác của server hay process khác đang dùng, nên vẫn có thể admit trong khi máy sắp OOM.
- **Số đo cũ không ai phát hiện.** Runtime chiếm nhiều hơn estimate thì sổ sách vẫn coi là đủ chỗ.

## Decision

1. **Ngân sách lấy từ OS khi khởi động.**
   - Có cgroup v2 với `memory.max` hữu hạn: ngân sách là `memory.max × 0.6`.
   - Không có: ngân sách là tổng RAM vật lý × 0.6.
   - `max_resident_bytes` trong config trở thành tùy chọn. Nếu có, nó là giới hạn trên của giá trị tính được, không thay thế nó.

2. **Admission xét thêm RAM đang trống thật.** Một runtime mới chỉ được admit khi thỏa cả hai điều kiện:
   - `bytes ≤ ngân sách − reserved_bytes` (sổ sách, như hiện tại);
   - `bytes + floor + pending ≤ available_now`. `pending` là tổng reservation của các build chưa xong. `available_now` là `MemAvailable` (Linux), `memory.max − (memory.current − inactive_file)` của cgroup chứa process, hoặc trang trống + file-backed + purgeable theo bộ đếm Mach VM (macOS; `sysinfo` trừ nhầm phần bộ nhớ nén nên báo thấp). Trừ `inactive_file` vì `memory.current` tính cả page cache thu hồi được. `floor` mặc định là 512 MiB.

   Không thỏa thì trả `MemoryPressure` như hiện tại. Probe đọc RAM chỉ đọc metadata của OS, đúng quy tắc "estimation must be cheap" đang có trong `acquire_version_until`.

   Thiếu RAM OS thì một acquire thường (không phải prewarm) evict lần lượt từng runtime **local** idle lâu nhất rồi xét lại (sửa đổi 2026-12-22). Trước đó đường này không evict, nên khi RAM trống nằm giữa `floor` và `bytes + floor`, model mới bị từ chối tới hết `idle_ttl_ms` dù có model idle. Unload chưa chắc trả RAM về OS vì allocator có thể giữ lại trang nhớ, nên có hai chốt để không mất runtime vô ích:
   - không evict gì nếu tổng reservation của các runtime local idle nhỏ hơn phần RAM còn thiếu;
   - dừng và trả `MemoryPressure` khi một lần unload không làm `available_now` tăng.

   Runtime từ xa không bị evict ở đây vì unload chúng gần như không trả RAM. Mỗi lần evict tăng `runtime_pressure_evictions`.

   Một estimate lớn hơn ngân sách thì không bao giờ admit được. Override hoặc giá trị mặc định lớn hơn ngân sách trả `Configuration`, không trả `MemoryPressure`. Giá trị đã học lớn hơn ngân sách bị kẹp về ngân sách khi dùng cho admission.

3. **Estimate lấy theo thứ tự sau:**
   1. Override trong `[provider_runtime.estimated_peak_bytes]`, nếu người vận hành có đặt. Bảng này trở thành tùy chọn và được phép rỗng.
   2. Giá trị đã học (mục 4) cho đúng dấu vân tay của runtime.
   3. Giá trị mặc định do `ProviderAdapterRegistration` khai báo. Adapter local khai báo một giá trị bảo thủ trong `LocalAdapterRegistration`; adapter không có `local` dùng 64 MiB.

   Giá trị đã học không được thấp hơn 1/4 giá trị mặc định khi dùng cho admission (sửa đổi 2026-12-22). Lần đo đầu có thể quá thấp vì allocator dùng lại trang đã free hoặc runtime khác unload cùng lúc.

   Dấu vân tay gồm adapter, `model_identity`, revision của asset, model đã chọn, số thread ONNX, và physical capacity của pool. Một trong các giá trị đó đổi thì dấu vân tay đổi và giá trị đã học cũ không còn được dùng. Quy tắc "đổi model hoặc execution settings thì đo lại" vì vậy được áp dụng tự động.

4. **Manager tự đo khi build.** Build đã đi qua semaphore `loads` (`max_parallel_loads`, mặc định 1). Với mỗi lần build của adapter local:
   - đọc RSS của process ngay trước `prepare_artifacts`;
   - lấy mẫu RSS mỗi 20 ms cho tới khi warmup xong. Trên macOS số này là physical footprint, không phải RSS, vì trang bị nén hoặc swap rời khỏi RSS (sửa đổi 2026-12-22). Warmup đã chạy một lượt infer mẫu nên đo được phần lớn peak lúc infer. Mọi OS dùng chung cách lấy mẫu này. `VmHWM` cùng `/proc/self/clear_refs` trên Linux để làm sau, nếu lấy mẫu bỏ sót peak;
   - `học = (peak − RSS trước) × 1.3`, làm tròn lên MiB;
   - lưu `max(giá trị cũ, học)` theo dấu vân tay. Giá trị đã học chỉ tăng, không giảm.

   Với adapter chưa có giá trị đã học, nếu `max_parallel_loads > 1` thì manager vẫn không cho build nào khác chạy song song với build đó, để phần RSS tăng thêm thuộc về đúng runtime đó. Quy tắc này chỉ loại trừ build; unload và inference của runtime khác vẫn có thể chạy cùng lúc.

   Adapter không có `local` không được đo. Chúng dùng giá trị mặc định ở mục 3.

5. **Giá trị đã học lưu trong application DB**, bảng `provider_runtime_memory_estimates(fingerprint PRIMARY KEY, adapter, peak_bytes, samples, updated_at)`, thêm bằng migration forward-only theo [ADR 0063](0063-forward-only-schema-migrations.md). Ghi xảy ra sau khi build xong, ngoài lock của registry. Ghi lỗi thì chỉ log, không làm build thất bại. Manager không có database thì giá trị chỉ được giữ trong bộ nhớ của process.

6. **Tự evict khi RAM thấp.** Một task nền đọc `available_now` mỗi 5 giây. Khi `available_now < floor`, nó lần lượt unload các runtime không còn lease và không bị retain, bắt đầu từ runtime idle lâu nhất, cho tới khi `available_now ≥ 2 × floor`, không còn gì để unload, hoặc một lần unload không làm `available_now` tăng. Điều kiện cuối ngăn task dọn sạch mọi runtime khi allocator chưa trả RAM về OS. Unload đi qua đường drain hiện có, nên accounting vẫn giữ tới khi có acknowledgement. Có counter `runtime_pressure_evictions`.

7. **Vượt estimate thì cảnh báo.** Sau mỗi build, nếu phần RSS đo được (số thô, chưa nhân biên 1.3) lớn hơn reservation đã giữ, manager log `warn` kèm adapter và hai con số, và tăng counter `runtime_estimate_exceeded`. Reservation của runtime đó không bị sửa giữa chừng. Giá trị mới chỉ áp dụng cho lần admission sau.

8. **Đo bộ nhớ đi qua trait `MemoryProbe`** (ngân sách, `available_now`, RSS của process). Bản production dùng `/proc`, cgroup và `sysinfo`. Test inject bản giả để admission không phụ thuộc máy chạy test.

## Consequences

- `[provider_runtime.estimated_peak_bytes]` không còn bắt buộc. Config cũ vẫn chạy, và các giá trị trong đó được ưu tiên như override.
- Validation đổi: bảng rỗng là hợp lệ. Mỗi giá trị vẫn phải `> 0` và không lớn hơn `max_resident_bytes` nếu có. Ngân sách tính từ OS chỉ biết lúc chạy, nên override lớn hơn ngân sách được cảnh báo khi khởi động và trả `Configuration` khi admission (mục 2).
- Allocator có thể dùng lại vùng nhớ đã free mà chưa trả OS, làm số đo của lần build sau thấp hơn thật. Quy tắc chỉ tăng giữ số lớn nhất từng đo nên estimate không giảm vì lỗi này.
- Giá trị đã học bị phồng vì nhiễu không tự giảm. Người vận hành sửa bằng override trong config hoặc xóa dòng trong bảng rồi khởi động lại.
- Lần build đầu của một dấu vân tay mới chỉ được bảo vệ bởi giá trị mặc định cộng điều kiện RAM thật. Như vậy an toàn hơn hiện tại (hiện adapter thiếu estimate là không nạp được, còn admission không biết RAM thật), nhưng kém chính xác hơn một số đo tay tốt.
- RSS là số của cả process. Phiên voice và allocator chạy trong lúc build làm nhiễu số đo. Biên ×1.3 và quy tắc chỉ tăng giảm sai lệch theo hướng an toàn nhưng không loại bỏ được. Hệ quả là estimate có xu hướng lớn dần theo thời gian.
- Peak lúc infer dài (TTS câu dài, nhiều worker cùng chạy) có thể vượt số học từ warmup. Mục 6 và mục 7 là lưới an toàn cho trường hợp này.
- Evict vì RAM thấp làm lần dùng tiếp theo phải nạp lại, tức là thêm độ trễ cold load cho phiên kế tiếp.
- `provider-runtime-bench` vẫn hữu ích để đo kỹ trước khi triển khai, nhưng không còn là bước bắt buộc.
- 25 harness test đang implement `RuntimeMaterializer::estimated_peak_bytes` sẽ phải đổi theo interface mới.

## Thứ tự triển khai

1. `MemoryProbe` và ngân sách lấy từ OS (mục 1, 8).
2. Admission xét RAM thật (mục 2).
3. Giá trị mặc định theo registration, config thành tùy chọn (mục 3).
4. Đo khi build, lưu vào DB, cảnh báo vượt estimate (mục 4, 5, 7).
5. Evict khi RAM thấp (mục 6).

Mỗi bước tự đứng được và có test riêng. Sau bước 3 thì không cần config nữa. Bước 4 và 5 làm estimate sát với thực tế hơn.
