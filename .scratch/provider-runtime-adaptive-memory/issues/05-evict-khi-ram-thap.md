# 05: Tự evict runtime idle khi RAM thấp

Status: needs-triage

**What to build:** Một task nền theo dõi RAM trống của OS. Khi RAM xuống dưới ngưỡng, nó unload lần lượt các runtime idle cho tới khi RAM hồi lại hoặc không còn gì để unload. Đây là lưới an toàn cho các estimate quá thấp.

Xem spec: [Task evict](../spec.md#task-evict-lifecyclers), invariant M1, M6. ADR: [0165](../../../docs/adr/0165-adaptive-provider-runtime-memory-admission.md), Decision 6.

**Blocked by:** 02

## Chi tiết

- Hằng số `PRESSURE_CHECK_INTERVAL` (5 s) trong `memory.rs`.
- `ProviderRuntimeManager::new` spawn thêm một task cạnh task `evict_expired`: cùng cách giữ `Weak`, cùng điều kiện dừng `stopping`.
- Mỗi chu kỳ:
  - đọc `probe.available_bytes()`. `None` thì bỏ qua chu kỳ (M1);
  - nếu `< PRESSURE_FLOOR_BYTES`: lặp `drain_idle_until(admission_deadline(), false, Some(1))`, đọc lại probe sau mỗi lần, dừng khi `available ≥ 2 × PRESSURE_FLOOR_BYTES` hoặc drain trả 0;
  - mỗi runtime drain được thì tăng `RuntimeCounter::PressureEviction`. `Eviction` vẫn tăng như hiện tại trong `finish_drain`.
- Không thêm điều kiện lọc mới. `begin_drains(expired_only = false)` đã loại runtime có lease, có waiter, và runtime retained còn healthy (M6). Nó cũng ưu tiên runtime healthy idle lâu nhất trước quarantined. Kiểm lại thứ tự này có hợp với evict vì RAM không: quarantined không trả RAM khi drain, nên đứng sau là đúng.
- Log `info` mỗi lần evict vì RAM, kèm `available_bytes` trước và sau.

## Acceptance

- [ ] `m6_pressure_evicts_idle_runtime`: hai runtime Ready idle, `FixedMemoryProbe` báo `available` dưới floor → runtime idle lâu nhất bị unload, `PressureEviction` = 1. Probe đổi lên `≥ 2 × floor` sau lần đầu → runtime thứ hai còn.
- [ ] `m6_pressure_skips_leased_and_retained`: runtime có lease và runtime retained healthy không bị unload dù `available` thấp.
- [ ] `m1_unknown_available_does_not_evict`: probe trả `None` → không unload gì.
- [ ] Accounting giữ đúng ADR 0071: `reserved_bytes` chỉ giảm sau unload acknowledgement.
- [ ] Task dừng khi manager `close()` hoặc bị drop. Test hiện có về shutdown vẫn pass.
- [ ] Test dùng `tokio::time::pause` hoặc gọi trực tiếp hàm một chu kỳ, không sleep thật 5 s.
- [ ] `scripts/agent-test.sh targeted provider_runtime vela-server` pass; `package vela-server` pass.

## Comments
