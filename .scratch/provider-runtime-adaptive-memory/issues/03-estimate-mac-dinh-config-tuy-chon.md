# 03: Estimate mặc định trong registration, bảng config thành tùy chọn

Status: resolved

**What to build:** Mọi adapter đã compile có estimate mà không cần dòng nào trong config. Bảng `[provider_runtime.estimated_peak_bytes]` thành override tùy chọn. Sau ticket này, bật `[provider_runtime]` không cần bảng estimate nữa.

Xem spec: [Thứ tự estimate](../spec.md#thứ-tự-estimate), [Dấu vân tay](../spec.md#dấu-vân-tay), [RuntimeMaterializer](../spec.md#runtimematerializer), [Config và validation](../spec.md#config-và-validation), [Tài liệu cần sửa](../spec.md#tài-liệu-cần-sửa), invariant M7, M9. ADR: [0165](../../../docs/adr/0165-adaptive-provider-runtime-memory-admission.md), Decision 3.

**Blocked by:** 01

## Chi tiết

**Registration**
- `LocalAdapterRegistration` thêm `default_peak_bytes_per_replica: u64`. Mọi adapter local khai báo giá trị này.
- Giá trị lấy từ bảng mẫu hiện có trong `config.example.toml`, chia cho physical capacity mà con số đó đã đo:
  - `campplus_sherpa` 256 MiB, `silero_onnx` 128 MiB;
  - `gipformer_sherpa_offline`, `sensevoice_sherpa_offline`, `kokoro_vi_lite_onnx`, `vifasttts_onnx` 512 MiB;
  - `kokoro_vi_onnx` 3 GiB;
  - `zerotts_onnx` 4 GiB cho 2 worker → 2 GiB mỗi replica.

  Adapter local nào không có trong bảng mẫu (ví dụ `vieneu`) thì đo bằng `provider-runtime-bench` rồi ghi số đo vào comment cạnh giá trị.
- Hằng số `REMOTE_DEFAULT_BYTES` (64 MiB) cho adapter không có `local`.

**Materializer**
- Thay `RuntimeMaterializer::estimated_peak_bytes` bằng `memory_profile` trả `MemoryProfile { configured_bytes, fingerprint, default_bytes }`.
- `FactoryMaterializer::memory_profile`:
  - giữ các kiểm tra hiện có (adapter local thuộc bộ cấu hình triển khai, thread trong `1..=128`);
  - `configured_bytes` lấy từ bảng config;
  - `fingerprint` theo spec (gồm cả `assets.revision()`), `None` với adapter không có `local`;
  - `default_bytes = default_peak_bytes_per_replica × physical_capacity`, hoặc `REMOTE_DEFAULT_BYTES`.
- Manager chọn estimate theo thứ tự `configured_bytes` → giá trị đã học (ticket này chưa có, bỏ qua bước này) → `default_bytes`.
- Mọi harness test đang implement `estimated_peak_bytes` (25 chỗ, tìm bằng grep) chuyển sang `memory_profile` với `configured_bytes: Some(<giá trị cũ>)`.
- `provider-runtime-bench` đang truyền bảng `{adapter: u64::MAX}` vào `FactoryMaterializer::new`. Giữ cách đó nếu vẫn biên dịch được, nếu không thì sửa tối thiểu.

**Config**
- `ProviderRuntimeConfig.estimated_peak_bytes`: `#[serde(default)]`. Validation chấp nhận bảng rỗng.
- Sửa comment "no fabricated default" trên `ProviderRuntimeConfig`.

**Tài liệu:** sửa bốn chỗ trong mục "Tài liệu cần sửa" của spec.

## Acceptance

- [ ] `m7_configured_estimate_wins`: có dòng config → estimate bằng giá trị config.
- [ ] Không có dòng config cho adapter local → estimate bằng `default_peak_bytes_per_replica × physical_capacity`.
- [ ] `m9_remote_adapter_has_no_fingerprint`: adapter không có `local` → `fingerprint` là `None`, estimate 64 MiB.
- [ ] Dấu vân tay đổi khi đổi số thread, physical capacity hoặc revision của asset, và giữ nguyên khi chỉ đổi key của provider.
- [ ] Giá trị mặc định lớn hơn `budget_bytes` → `Configuration` (M10, kiểm tra đã có từ ticket 01).
- [ ] Config có `[provider_runtime]` nhưng không có bảng estimate parse, validate và khởi động được manager.
- [ ] Adapter local không thuộc bộ cấu hình triển khai vẫn trả `Configuration`, như trước.
- [ ] Mọi adapter local trong `compiled_provider_adapter_registry()` có `default_peak_bytes_per_replica > 0` (test duyệt registry).
- [ ] `scripts/agent-test.sh targeted provider_runtime vela-server` pass; `package vela-server` pass.

## Comments

## Answer

Estimate bộ nhớ mặc định theo adapter, bảng config trở thành tuỳ chọn; registry gọi `self.builder.memory_profile(&snapshot)?.estimate_bytes()` (commit bafc35c4, merge 788706bb).
Lưu ý: fingerprint của thư viện ONNX và Kokoro G2P giờ được tính lazy, nên thiếu thư viện ONNX sẽ lỗi ở lần acquire đầu tiên thay vì lúc khởi động.
Chưa xác minh việc compile của provider-runtime-bench.
