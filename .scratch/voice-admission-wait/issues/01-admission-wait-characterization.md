# 01 — Test đặc tả hàng đợi admission

Status: resolved
Type: task
Blocked by: —

## Bối cảnh

Mục 3 và 4.3 của tài liệu thiết kế; invariant W1–W6 của spec. Ticket này viết test trước cho Interface ở ticket 02, qua `ProviderRuntimeAdmission` và không cần provider thật.

## Việc cần làm

Tạo test trong `src/workers/admission/tests.rs` theo Interface đích:

```rust
pub fn admit_voice(&self, now: Instant, deadline: Instant) -> VoiceAdmission;
pub enum VoiceAdmission { Admitted(ProviderCapacityPermit), Waiting(AdmissionWait), Refused }
impl AdmissionWait { pub fn poll(&mut self, now: Instant) -> WaitPoll; }
pub enum WaitPoll { Admitted(ProviderCapacityPermit), Pending, Refused }
```

Thời gian do test truyền vào; không `sleep`.

| Test | Kịch bản | Kết quả |
|---|---|---|
| S1 | Quota 1 đang dùng; A chờ; permit nhả ở `t+200ms`; poll ở `t+200ms` | `Admitted` |
| S2 | Quota 1 đang dùng suốt; poll ở `deadline` | `Refused` |
| S4 | A rồi B chờ; một permit nhả | A `Admitted`, B `Pending` |
| S4b | A đang chờ; C gọi `admit_voice` khi vừa có chỗ | C `Waiting`, A được admit trước |
| S5 | A chờ; `try_admit(Diagnostic)` và `try_admit(Background)` ngay sau khi permit nhả | Cả hai `Err(Capacity)`; A `Admitted` |
| S8 | Quota ghép: A chờ trên X∧Y; B chỉ cần Y còn chỗ, không chung X | B `Admitted` ngay |
| S8b | A chờ trên X∧Y; B cần Y; Y có chỗ nhưng X chưa | B `Waiting` (A chờ trước trên Y) |
| W4 | A chờ rồi bị drop; B chờ; permit nhả | B `Admitted` |
| S10 | A chờ; admission đóng | Lượt poll kế tiếp `Refused` |
| Còn chỗ | Không ai chờ, quota còn chỗ | `admit_voice` trả `Admitted` ngay, không tạo wait |

## Lưu ý

- Test được phép chưa biên dịch cho tới khi ticket 02 thêm API; nếu cần commit riêng, đánh dấu `#[ignore = "ticket 02"]` thay vì xoá assertion.
- Test hiện có của `try_admit` phải giữ nguyên và vẫn PASS.
- Cách đóng admission cho S10 dùng đúng đường mà runtime dùng khi shutdown (xem `SlotRuntime::admit` và `wait_until_idle`); nếu chưa có hàm đóng ở `ProviderRuntimeAdmission`, ghi rõ trong Comments để ticket 02 thêm.

## Acceptance

- [x] Mọi test trong bảng có mặt, đặt tên theo mã kịch bản.
- [x] Sau ticket 02: `targeted workers::admission vela-server` PASS.

## Comments

- Added deterministic characterization cases for S1, S2, S4, S4b, S5, S8, S8b, W4, S10 and immediate admission at the agreed `ProviderRuntimeAdmission` seam. Tests use supplied `Instant` values and do not sleep.
- `scripts/agent-test.sh targeted workers::admission vela-server`: FAIL (exit 101, 229s), because the base branch does not yet define `admit_voice`, `VoiceAdmission`, `WaitPoll`, or the admission-close API. This is the explicit dependency on ticket 02; the test assertions remain in place for that ticket to implement and run.
- At ticket 01 commit time, package and common gates were NOT_RUN because the new tests could not compile before ticket 02; the integration gates are recorded below.

2026-11-18 — integration gates:

- `targeted workers::admission vela-server`: PASS (16 passed, 0 failed); the FIFO characterization assertions remain unchanged.
- Final `package vela-server`: PASS (589s); workspace `full`: PASS (628s).
- `check vela-server`, `cargo fmt --all -- --check`, and clippy via `scripts/agent-test.sh`: PASS.
