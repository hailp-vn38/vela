# 01: `MemoryProbe` và ngân sách lấy từ OS

Status: resolved

**What to build:** Manager có một nguồn đọc bộ nhớ của OS, thay được trong test, và tính ngân sách từ nguồn đó thay cho hằng số `max_resident_bytes`. Admission vẫn chỉ so với sổ sách. Ticket này chỉ đổi giá trị ngân sách.

Xem spec: [MemoryProbe](../spec.md#memoryprobe-servicesproviderruntimememoryrs-mới), [Ngân sách](../spec.md#ngân-sách), [Config và validation](../spec.md#config-và-validation). Invariant M1, M10. ADR: [0165](../../../docs/adr/0165-adaptive-provider-runtime-memory-admission.md), Decision 1, 2 (đoạn về estimate lớn hơn ngân sách), 8.

**Blocked by:** —

## Chi tiết

- Module mới `services/provider/runtime/memory.rs`: trait `MemoryProbe`, `OsMemoryProbe`, `FixedMemoryProbe` cho test.
- `OsMemoryProbe` theo spec:
  - Linux: tìm cgroup của process từ `/proc/self/cgroup` (dòng `0::<path>`), đọc `memory.max`, `memory.current`, `memory.stat` dưới `/sys/fs/cgroup/<path>/`. `available = memory.max − (memory.current − inactive_file)`. Nếu `memory.max` là `max` hoặc không đọc được thì dùng `/proc/meminfo`. RSS từ `/proc/self/statm`.
  - Tách phần parse thành hàm nhận nội dung file, để test bằng chuỗi cố định.
  - macOS: `sysinfo`. Thêm feature `process` vào `sysinfo` ở `Cargo.toml` của workspace (hiện chỉ có `system`, `disk`).
- Chạy thử `OsMemoryProbe` trên máy macOS dev và ghi `limit`, `available` đo được vào mục Comments của ticket này. Nếu `available` thấp bất thường do memory compression thì dừng lại, báo trước khi làm ticket 02.
- Hằng số `BUDGET_FRACTION`, `FALLBACK_BUDGET_BYTES` trong module này.
- `RuntimeLimits.max_resident_bytes` thành `Option<u64>` với `#[serde(default)]`. `validate()` chỉ kiểm `> 0` khi có mặt.
- `ProviderRuntimeManager::new` nhận thêm `Arc<dyn MemoryProbe>`, tính `budget_bytes` một lần và dùng nó ở mọi chỗ đang đọc `limits.max_resident_bytes`.
- M1: probe trả `None` thì dùng `max_resident_bytes` trong config, không có thì `FALLBACK_BUDGET_BYTES`. Log `warn` một lần.
- `config/validation.rs`: các giá trị trong bảng estimate chỉ so với `max_resident_bytes` khi `max_resident_bytes` có mặt. Bảng vẫn bắt buộc ở ticket này (ticket 03 mới gỡ).
- Startup (`app/startup.rs`) truyền `OsMemoryProbe`. Mọi chỗ tạo manager trong test truyền `FixedMemoryProbe` với giới hạn lớn, để hành vi test hiện có không đổi.
- `RuntimeAccounting` thêm `budget_bytes`.
- M10: trong `acquire_version_until`, `bytes > budget_bytes` trả `Configuration` và log `warn` (adapter, bytes, budget), thay vì `MemoryPressure`. Khi tạo manager, mỗi override trong bảng estimate lớn hơn `budget_bytes` được log `warn` một lần.

## Acceptance

- [ ] `m1_unknown_probe_falls_back_to_configured_budget`: probe trả `None` và config có `max_resident_bytes` → ngân sách bằng giá trị config.
- [ ] `m1_unknown_probe_without_config_uses_fallback`: probe `None`, không có config → 8 GiB.
- [ ] Probe báo giới hạn 10 GiB, config 4 GiB → ngân sách 4 GiB. Probe 10 GiB, không có config → 6 GiB.
- [ ] Admission trả `MemoryPressure` khi estimate vượt `budget_bytes − reserved_bytes` (test hiện có, chỉ đổi cách dựng manager).
- [ ] `m10_estimate_above_budget_is_configuration`: estimate lớn hơn `budget_bytes` → `Configuration`, không build, `reserved_bytes` không đổi.
- [ ] Parse cgroup: `memory.max = 4 GiB`, `memory.current = 3 GiB`, `inactive_file = 1 GiB` → `available = 2 GiB`. `memory.max = max` → dùng `/proc/meminfo`. Đường cgroup lấy từ `/proc/self/cgroup`.
- [ ] `OsMemoryProbe` trên máy chạy test trả `Some` cho cả ba hàm, với `0 < available ≤ limit`.
- [ ] Config cũ có `max_resident_bytes` vẫn parse và validate như trước.
- [ ] `scripts/agent-test.sh targeted provider_runtime vela-server` pass; `package vela-server` pass.

## Comments

- macOS dev (16 GiB, sysinfo 0.37): `limit` = 17179869184 (16 GiB). `available_memory()` returns 0 on this host, so the probe uses `total - used_memory()` = about 4.6 GiB (used 12.5 GiB, which includes compressed pages). Budget at 0.6 is about 9.6 GiB; not abnormal for this load. `process` feature does not exist in sysinfo 0.37 (process support is in `system`), so Cargo.toml is unchanged.

## Answer

Đã thêm `MemoryProbe`/`OsMemoryProbe`/`FixedMemoryProbe` và tính ngân sách từ OS thay cho hằng số `max_resident_bytes` (nay là `Option<u64>`), commit 23184217 (merge 0f9bcfb6).
Trên macOS `sysinfo` `available_memory()` trả 0 nên probe dùng `total − used_memory`; chi tiết đo ở mục Comments.
