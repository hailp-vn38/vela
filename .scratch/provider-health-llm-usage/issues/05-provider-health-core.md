# 05: Provider Health: state machine và interface

**What to build:** Module `ProviderHealth`: giữ health trong RAM, áp quy tắc chuyển trạng thái, phát snapshot qua `watch`, có `check_now` và `observe`. Probe đi qua seam nội bộ, ticket này chỉ dùng probe giả. Chưa có lịch.

**Blocked by:** —

Status: resolved

Spec: [provider-health-llm-usage](../spec.md)

- [x] `services/provider/health/mod.rs`:
  - `HealthStatus`, `HealthReason`, `HealthSource`, `HealthEntry`, `HealthSnapshot { entries: BTreeMap<String, HealthEntry>, generated_at }`;
  - serde snake_case, `detail` ≤ 200 ký tự và đã lọc secret/URL có token.
- [x] Interface:
  - `snapshot() -> watch::Receiver<Arc<HealthSnapshot>>`;
  - `async check_now(&ProviderRef) -> HealthEntry`: timeout 10s, single-flight theo key;
  - `observe(&ProviderRef, HealthSignal)`: đồng bộ, không await.
- [x] Seam nội bộ `trait Prober { async fn probe(&self, &ProviderRef) -> ProbeOutcome }` và `trait Clock`. Ticket này chỉ có adapter giả. Adapter thật ở ticket 06.
- [x] Quy tắc chuyển trạng thái đúng bảng trong spec. `consecutive_failures` reset khi thành công. Tín hiệu bị bỏ qua thì không đổi `checked_at`.
- [x] Đồng bộ danh sách provider: `sync_catalog(Vec<(ProviderRef, enabled)>)`. Thêm entry `Unknown`, xoá provider đã xoá. Disabled → `Unknown(Disabled)`.
- [x] Đặt `ProviderHealth` vào AppState. Chưa có task nền.
- [x] Test với fake clock và fake prober:
  - mọi dòng của bảng chuyển trạng thái;
  - single-flight: hai `check_now` đồng thời chỉ gọi probe một lần;
  - timeout → `Timeout`;
  - `sync_catalog` thêm/xoá;
  - subscriber nhận giá trị mới nhất.
- [x] `scripts/agent-test.sh targeted 'services::provider::health::tests::' vela-server` qua (6/6).

## Comments

- 2026-11-17: Lần chạy `targeted health` đầu thất bại lúc compile do key dùng cho task single-flight bị move; đã tách key cho task. Lần sau bắt được test red vì chuỗi Bearer chưa che token; đã sửa sanitizer và giới hạn API nội bộ đúng visibility.
- 2026-11-17: `scripts/agent-test.sh targeted 'services::provider::health::tests::' vela-server` PASS, 6 passed, 0 failed. Các test bao phủ state transitions, ignored signals, catalog sync, single-flight, timeout, snapshot subscription và sanitizer.
