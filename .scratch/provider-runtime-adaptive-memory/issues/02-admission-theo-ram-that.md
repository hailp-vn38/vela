# 02: Admission xét RAM đang trống thật

Status: resolved

**What to build:** Một runtime mới chỉ được admit khi RAM thật của OS còn đủ cho nó, cộng ngưỡng an toàn và phần đã giữ chỗ cho các build chưa xong. Nếu không đủ thì trả `MemoryPressure` như khi sổ sách hết chỗ.

Xem spec: [Điều kiện RAM thật](../spec.md#điều-kiện-ram-thật), invariant M1, M2, M11. ADR: [0165](../../../docs/adr/0165-adaptive-provider-runtime-memory-admission.md), Decision 2.

**Blocked by:** 01

## Chi tiết

- Hằng số `PRESSURE_FLOOR_BYTES` (512 MiB) trong `memory.rs`.
- `acquire_version_until`: đọc `probe.available_bytes()` **trước** khi lấy lock của registry (M2).
- Trong lock, ở nhánh cold admission (nhánh hiện đang kiểm `max_resources` và `max_resident_bytes`):
  - tính `pending_build_bytes` = tổng `bytes` của các entry owner đang `Queued` hoặc `Loading`;
  - nếu `available` là `Some(a)` và `bytes + PRESSURE_FLOOR_BYTES + pending_build_bytes > a` thì trả `Joined::OsMemoryShort` (biến thể mới của enum nội bộ `Joined`).
  - Entry `Loading` có thể đã chiếm một phần RAM nên bị tính hai lần. Cố ý bảo thủ, giữ nguyên.
- M11: `acquire_admitted` đổi `Joined::OsMemoryShort` thành `Err(RuntimeError::MemoryPressure)` ngay, không gọi `evict_pressure_until`. Thiếu chỗ trong sổ sách vẫn evict như hiện tại. API công khai không đổi.
- Nhánh alias của shared resource không kiểm điều kiện này, vì nó không giữ thêm bộ nhớ.
- `available` là `None` thì bỏ qua điều kiện (M1).
- `RuntimeAccounting` thêm `available_bytes: Option<u64>`, đọc từ probe lúc gọi `accounting()`.

## Acceptance

- [ ] `m2_admission_refuses_when_os_memory_is_short`: sổ sách còn chỗ, nhưng `available` nhỏ hơn `bytes + floor` → `MemoryPressure`, không build, `reserved_bytes` không đổi.
- [ ] `m2_pending_builds_count_against_available`: một build đang `Loading` giữ X bytes; admission thứ hai cần Y bytes với `available < X + Y + floor` → `MemoryPressure`.
- [ ] `m2_shared_alias_ignores_os_memory`: alias vào resource đã Ready vẫn được admit khi `available` thấp.
- [ ] `m11_os_shortage_does_not_evict`: có một runtime Ready idle, sổ sách còn chỗ, `available` thấp, `evict_on_pressure` bật → `MemoryPressure`, runtime idle vẫn Ready, `Eviction` không tăng.
- [ ] Sổ sách hết chỗ và `available` đủ → vẫn evict LRU rồi admit như hiện tại (test hiện có vẫn pass).
- [ ] `m1_unknown_available_skips_os_check`: probe trả `None` → admission chỉ xét sổ sách.
- [ ] Đổi `FixedMemoryProbe` giữa hai lần acquire thì kết quả đổi theo. Probe được đọc mỗi lần, không cache.
- [ ] `scripts/agent-test.sh targeted provider_runtime vela-server` pass; `package vela-server` pass.

## Comments

## Answer

Đã thêm admission theo RAM thật và lỗi OsMemoryShort, merge cùng ticket 03 (registry giữ memory_profile(&snapshot)?.estimate_bytes()), commit 8104ba86.
Filter của agent-test.sh targeted là `provider_runtime_manager`.
