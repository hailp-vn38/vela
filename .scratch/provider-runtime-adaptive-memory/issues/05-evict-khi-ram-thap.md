# 05: Tự evict runtime idle khi RAM thấp

Status: resolved

**What to build:** Một task nền theo dõi RAM trống của OS. Khi RAM xuống dưới ngưỡng, nó unload lần lượt các runtime idle cho tới khi RAM hồi lại hoặc không còn gì để unload. Đây là lưới an toàn cho các estimate quá thấp.

Xem spec: [Task evict](../spec.md#task-evict-lifecyclers), invariant M1, M6. ADR: [0165](../../../docs/adr/0165-adaptive-provider-runtime-memory-admission.md), Decision 6.

**Blocked by:** 02

## Chi tiết

- Hằng số `PRESSURE_CHECK_INTERVAL` (5 s) trong `memory.rs`.
- `ProviderRuntimeManager::new` spawn thêm một task cạnh task `evict_expired`: cùng cách giữ `Weak`, cùng điều kiện dừng `stopping`.
- Mỗi chu kỳ:
  - đọc `probe.available_bytes()`. `None` thì bỏ qua chu kỳ (M1);
  - nếu `< PRESSURE_FLOOR_BYTES`: lặp `drain_idle_until(admission_deadline(), false, Some(1))`, đọc lại probe sau mỗi lần. Dừng chu kỳ khi gặp điều kiện đầu tiên:
    - `available ≥ 2 × PRESSURE_FLOOR_BYTES`;
    - drain trả `Ok(0)`;
    - drain trả `Err` (`Quarantined` hoặc `Timeout`): log `warn`, chờ chu kỳ sau;
    - `available` sau drain không lớn hơn trước drain (allocator chưa trả RAM về OS);
  - mỗi runtime drain được thì tăng `RuntimeCounter::PressureEviction`. `Eviction` vẫn tăng như hiện tại trong `finish_drain`.
- Không thêm điều kiện lọc mới. `begin_drains(expired_only = false)` đã loại runtime có lease, có waiter, và runtime retained còn healthy (M6). Nó cũng ưu tiên runtime healthy idle lâu nhất trước quarantined. Giữ nguyên thứ tự này để task evict và `evict_expired` đi chung một đường. Runtime quarantined trong danh sách đã Ready và có `unload_ready`, nên drain chúng cũng trả RAM.
- Log `info` mỗi lần evict vì RAM, kèm `available_bytes` trước và sau.

## Acceptance

- [ ] `m6_pressure_evicts_idle_runtime`: hai runtime Ready idle, `FixedMemoryProbe` báo `available` dưới floor → runtime idle lâu nhất bị unload, `PressureEviction` = 1. Probe đổi lên `≥ 2 × floor` sau lần đầu → runtime thứ hai còn.
- [ ] `m6_pressure_stops_without_progress`: ba runtime Ready idle, `available` dưới floor và không đổi sau drain → chỉ một runtime bị unload trong chu kỳ đó.
- [ ] Drain trả `Err` → chu kỳ dừng, task vẫn chạy ở chu kỳ sau.
- [ ] `m6_pressure_skips_leased_and_retained`: runtime có lease và runtime retained healthy không bị unload dù `available` thấp.
- [ ] `m1_unknown_available_does_not_evict`: probe trả `None` → không unload gì.
- [ ] Accounting giữ đúng ADR 0071: `reserved_bytes` chỉ giảm sau unload acknowledgement.
- [ ] Task dừng khi manager `close()` hoặc bị drop. Test hiện có về shutdown vẫn pass.
- [ ] Test dùng `tokio::time::pause` hoặc gọi trực tiếp hàm một chu kỳ, không sleep thật 5 s.
- [ ] `scripts/agent-test.sh targeted provider_runtime vela-server` pass; `package vela-server` pass.

## Comments

## Answer

Đã thêm evict khi RAM thấp (merge 56c88b9e, ticket 05). Implementer bỏ qua bước red-first; `package vela-server` chưa chạy xong do đầy đĩa nên đã được chạy lại khi merge.
