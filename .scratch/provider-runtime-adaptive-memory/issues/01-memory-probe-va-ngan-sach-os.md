# 01: `MemoryProbe` và ngân sách lấy từ OS

Status: needs-triage

**What to build:** Manager có một nguồn đọc bộ nhớ của OS, thay được trong test, và tính ngân sách từ nguồn đó thay cho hằng số `max_resident_bytes`. Admission vẫn chỉ so với sổ sách. Ticket này chỉ đổi giá trị ngân sách.

Xem spec: [MemoryProbe](../spec.md#memoryprobe-servicesproviderruntimememoryrs-mới), [Ngân sách](../spec.md#ngân-sách), [Config và validation](../spec.md#config-và-validation). ADR: [0165](../../../docs/adr/0165-adaptive-provider-runtime-memory-admission.md), Decision 1, 8.

**Blocked by:** —

## Chi tiết

- Module mới `services/provider/runtime/memory.rs`: trait `MemoryProbe`, `OsMemoryProbe` (Linux: cgroup v2 rồi `/proc`; macOS: `sysinfo`), `FixedMemoryProbe` cho test.
- Hằng số `BUDGET_FRACTION`, `FALLBACK_BUDGET_BYTES` trong module này.
- `RuntimeLimits.max_resident_bytes` thành `Option<u64>` với `#[serde(default)]`. `validate()` chỉ kiểm `> 0` khi có mặt.
- `ProviderRuntimeManager::new` nhận thêm `Arc<dyn MemoryProbe>`, tính `budget_bytes` một lần và dùng nó ở mọi chỗ đang đọc `limits.max_resident_bytes`.
- M1: probe trả `None` thì dùng `max_resident_bytes` trong config, không có thì `FALLBACK_BUDGET_BYTES`. Log `warn` một lần.
- `config/validation.rs`: các giá trị trong bảng estimate chỉ so với `max_resident_bytes` khi `max_resident_bytes` có mặt. Bảng vẫn bắt buộc ở ticket này (ticket 03 mới gỡ).
- Startup (`app/startup.rs`) truyền `OsMemoryProbe`. Mọi chỗ tạo manager trong test truyền `FixedMemoryProbe` với giới hạn lớn, để hành vi test hiện có không đổi.
- `RuntimeAccounting` thêm `budget_bytes`.

## Acceptance

- [ ] `m1_unknown_probe_falls_back_to_configured_budget`: probe trả `None` và config có `max_resident_bytes` → ngân sách bằng giá trị config.
- [ ] `m1_unknown_probe_without_config_uses_fallback`: probe `None`, không có config → 8 GiB.
- [ ] Probe báo giới hạn 10 GiB, config 4 GiB → ngân sách 4 GiB. Probe 10 GiB, không có config → 6 GiB.
- [ ] Admission trả `MemoryPressure` khi estimate vượt `budget_bytes − reserved_bytes` (test hiện có, chỉ đổi cách dựng manager).
- [ ] `OsMemoryProbe` trên máy chạy test trả `Some` cho cả ba hàm, với `0 < available ≤ limit`.
- [ ] Config cũ có `max_resident_bytes` vẫn parse và validate như trước.
- [ ] `scripts/agent-test.sh targeted provider_runtime vela-server` pass; `package vela-server` pass.

## Comments
