# 04: Đo RSS khi build, lưu giá trị đã học, cảnh báo vượt estimate

Status: resolved

**What to build:** Mỗi lần build adapter local, manager đo phần RSS tăng thêm và lưu giá trị đã học theo dấu vân tay vào application DB. Admission sau đó dùng giá trị này, kể cả sau restart. Số đo thật vượt reservation thì có cảnh báo.

Xem spec: [EstimateStore](../spec.md#estimatestore), [Bảng](../spec.md#bảng-migration-0149_provider_runtime_memory_estimatessql), [Đo khi build](../spec.md#đo-khi-build-registryrs-closure-trong-thread-provider-load), invariant M3, M4, M5, M8, M10. ADR: [0165](../../../docs/adr/0165-adaptive-provider-runtime-memory-admission.md), Decision 4, 5, 7.

**Blocked by:** 03

## Chi tiết

**Lưu trữ**
- Migration mới (số kế tiếp, dự kiến `0149_provider_runtime_memory_estimates.sql`) theo spec, forward-only.
- `database/provider_runtime_estimates.rs`: `load_all` và `record` với upsert `max` và `samples + 1`.
- Trait `EstimateStore`, bản `DatabaseEstimateStore` và `MemoryEstimateStore`. Manager nhận `Arc<dyn EstimateStore>` khi khởi tạo, đọc `load_all` một lần vào `Mutex<HashMap<String, u64>>`.
- Startup truyền `DatabaseEstimateStore` khi có database, ngược lại truyền `MemoryEstimateStore`.

**Đo**
- Trong closure của thread `provider-load` (`registry.rs`, quanh `prepare_artifacts` và `build`/`build_draft`):
  - đọc `rss_before`, chạy thread lấy mẫu mỗi `RSS_SAMPLE_INTERVAL`, giữ max;
  - sau khi build trả về: dừng thread lấy mẫu, đọc một mẫu cuối.
- Chỉ học khi build `Ok`, có `fingerprint`, đọc được cả hai số RSS, và `peak > rss_before`.
- `measured = ceil_mib(peak − rss_before)`, `learned = ceil_mib(measured × LEARN_MARGIN)`.
- Thứ tự sau khi build xong:
  1. gọi `complete` như hiện tại;
  2. cập nhật map trong bộ nhớ bằng `max`;
  3. gọi `store.record` ngoài lock.

  `record` lỗi thì log `warn` và tiếp tục (M5).
- `measured > bytes` đã giữ chỗ (số thô, không nhân biên) thì log `warn` với `adapter`, `reserved_bytes`, `measured_bytes` và tăng `RuntimeCounter::EstimateExceeded`. Không sửa `entry.bytes` (M4).
- Thứ tự estimate thành `configured_bytes` → map đã học → `default_bytes`.
- M10: giá trị đã học lớn hơn `budget_bytes` thì dùng `budget_bytes` cho admission và log `warn` một lần cho mỗi dấu vân tay. Map và DB vẫn giữ số gốc.

**Build một mình (M8)**
- Ở `acquire_version_until`, ghi lại trong entry hoặc tham số build là dấu vân tay này chưa có trong map.
- Khi đó `build` giữ đủ `max_parallel_loads` permit của `loads` trong cửa sổ đo:
  - đường thường: `acquire_many_owned(max_parallel_loads)` thay vì một permit;
  - đường `preclaimed_load` (build speculative): nhả permit đang giữ rồi lấy lại cả `max_parallel_loads` permit (giữ một permit trong lúc chờ phần còn lại thì hai build speculative sẽ deadlock).
- M8 chỉ loại trừ build. Unload và inference trên runtime đang Ready vẫn chạy song song; không chặn chúng.

**Quan sát:** `RuntimeAccounting.learned_estimates` = số dòng trong map.

## Acceptance

- [ ] `m3_learned_estimate_only_grows`: học 300 MiB rồi 200 MiB → giữ 300 MiB, cả trong map và trong DB.
- [ ] Học xong thì admission kế tiếp của cùng dấu vân tay dùng giá trị đã học. Dấu vân tay khác thì dùng `default_bytes`.
- [ ] Giá trị đã học còn sau khi tạo lại manager với cùng `DatabaseEstimateStore` (test với SQLite tạm).
- [ ] `m4_reservation_unchanged_after_learning`: `reserved_bytes` và `entry.bytes` của runtime đang Ready không đổi sau khi học.
- [ ] `m5_store_failure_does_not_fail_build`: `record` trả lỗi → runtime vẫn Ready.
- [ ] `m7_configured_estimate_beats_learned`: có dòng config thì giá trị đã học không được dùng cho admission (nhưng vẫn được ghi).
- [ ] `m8_unlearned_build_runs_alone`: `max_parallel_loads = 2`; build đầu của dấu vân tay mới đang chạy thì build thứ hai không bắt đầu cho tới khi build đầu xong.
- [ ] `m9_remote_build_is_not_measured`: build adapter không có `local` không ghi gì vào store.
- [ ] Số đo thô vượt reservation thì `EstimateExceeded` tăng 1. Số đo thô nằm trong reservation nhưng `measured × 1.3` vượt thì không tăng.
- [ ] `m10_learned_estimate_clamped_to_budget`: giá trị đã học lớn hơn `budget_bytes` → admission dùng `budget_bytes`, không trả `Configuration`; DB vẫn giữ số gốc.
- [ ] Build lỗi hoặc Quarantined không học.
- [ ] `scripts/agent-test.sh targeted provider_runtime vela-server` pass; `targeted database vela-server` pass; `package vela-server` pass.

## Comments

## Answer

Đã đo peak khi build, lưu estimate học được vào DB (migration 0149) và cảnh báo khi vượt estimate (EstimateExceeded). Commit 3680097b.
Lệch so với kế hoạch (M8): build speculative nhả permit rồi acquire toàn bộ permit thay vì merge, để tránh deadlock.
