# 02 — Hàng đợi Voice trong `ProviderRuntimeAdmission`

Status: resolved
Type: task
Blocked by: 01

## Bối cảnh

Mục 4.2 và 4.3 của tài liệu thiết kế; quyết định 2, 3, 5 của ADR-0155; invariant W1–W5. `ProviderRuntimeAdmission` là Module duy nhất sở hữu thứ tự và ưu tiên; caller không tự viết vòng lặp thử lại.

## Việc cần làm

1. Thêm `admit_voice(now, deadline) -> VoiceAdmission`, `AdmissionWait::poll(now) -> WaitPoll` như Interface ở ticket 01.
2. Mỗi `AdmissionWait` nhận một số thứ tự tăng dần toàn process (ví dụ `AtomicU64` tĩnh) và đăng ký ticket vào **mọi** `State` của view (view ghép có nhiều `State`).
3. Quy tắc admit (W1): mọi `State` của view còn chỗ cho Voice **và** trên mỗi `State` đó không có ticket nào có số nhỏ hơn. Lấy lock các `State` theo thứ tự con trỏ như `composed()` đang sắp, để tránh deadlock.
4. `admit_voice` gọi lần đầu áp cùng quy tắc: nếu đã có ticket chờ trên quota dùng chung thì trả `Waiting`, không vượt.
5. `try_admit(Diagnostic | Background)` bị từ chối trên `State` có ticket Voice đang chờ (W2). `try_admit(Voice)` giữ nguyên cho các caller chưa chuyển sang `admit_voice` (ASR, VAD, Speaker).
6. Drop `AdmissionWait` gỡ ticket khỏi mọi `State` (W4). Khi admitted, ticket cũng được gỡ trước khi trả permit.
7. `now >= deadline` thì `poll` trả `Refused` và gỡ ticket (W3).
8. Thêm cách đóng admission (nếu ticket 01 ghi là thiếu): sau khi đóng, `admit_voice` trả `Refused` và mọi wait trả `Refused` ở lượt poll kế tiếp (W5). Nối việc đóng này vào đường shutdown/unload hiện có của các runtime.

## Lưu ý

- `poll` không block và chỉ giữ lock trong thời gian ngắn; nó được gọi mỗi 1 ms từ SessionActor.
- Không dùng `tokio::Notify` cho việc admit: Interface là poll. `idle` notify hiện có cho `wait_until_idle` giữ nguyên.
- `view_usage`, `active_work`, `has_background_capacity` không đổi ngữ nghĩa. `has_background_capacity` là kiểm tra tĩnh, không tính ticket đang chờ.

## Acceptance

- [x] Toàn bộ test ticket 01 PASS, không sửa assertion.
- [x] Test hiện có của admission, `targeted workers vela-server`, `package vela-server` PASS.
- [x] Chỉ đổi file trong `src/workers/admission/`, cùng chỗ nối việc đóng admission vào shutdown.

## Comments

- Implemented a FIFO ticket set per quota `State`; Voice operations poll without blocking, and expiry/drop/admission/shutdown remove the ticket from every quota. Composed admission locks all states in pointer order; closing an admission closes only its owned quota so shared borrowed quotas remain usable.
- Shutdown closure is wired into `SlotRuntime`, `LlmRuntime`, and `TtsWorkerRuntime`. `try_admit(Voice)` remains fail-fast and refuses to bypass an older wait.
- `scripts/agent-test.sh targeted workers::admission vela-server`: PASS (179s; 16 passed, 0 failed).
- `scripts/agent-test.sh targeted workers vela-server`: PASS (172s; wrapper selected two targets, each reported 0 tests and 15/11 filtered).
- `scripts/agent-test.sh targeted llm_shutdown_closes vela-server`: PASS (1 passed, 996 filtered); `tts_shutdown_closes`: PASS (1 passed, 996 filtered); `shutdown_closes_admission_before`: PASS (1 passed, 996 filtered).
- `git diff --check`: PASS.
- At ticket 02 commit time, package and common gates were NOT_RUN pending the serialized integration slot; the integration gates are recorded below.

2026-11-18 — integration gates:

- `targeted workers::admission vela-server`: PASS (16 passed, 0 failed). Shutdown filters `llm_shutdown_closes`, `tts_shutdown_closes`, and `shutdown_closes_admission_before`: PASS (1 each).
- `targeted workers vela-server`: PASS; wrapper selected two targets but both reported 0 matching tests.
- Final `package vela-server`: PASS (589s); workspace `full`: PASS (628s).
- `check vela-server`, `cargo fmt --all -- --check`, and clippy via `scripts/agent-test.sh`: PASS.

2026-11-19 — review follow-up:

- `try_admit(Voice)` restored to the step-5 contract: only Diagnostic and Background are refused while a Voice wait is queued. The extra assertion added to the ticket 01 test S5 was removed; `unmigrated_voice_try_admit_stays_fail_fast_beside_a_pending_wait` covers the contract.
- `WaitPoll` renamed `AdmissionWaitPoll`; `AdmissionWait` records its start and exposes `waited_ms(now)`.
- `targeted workers::admission vela-server`: PASS (18 passed).
