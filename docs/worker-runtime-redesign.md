# Thiết kế lại Inference Worker Runtime

Trạng thái: Proposed. ADR đi kèm: [ADR-0154](adr/0154-shared-slot-core-for-pinned-workers.md). Tracker: [`.scratch/worker-runtime-redesign/`](../.scratch/worker-runtime-redesign/spec.md).

Tài liệu dùng thuật ngữ của `CONTEXT.md` (Inference Worker Runtime, Worker Cleanup Acknowledgement, VAD Capture Cycle, Generation ID, Worker Runtime Configuration) và từ vựng thiết kế Module, Interface, Depth, Seam, Adapter, Leverage, Locality.

## 1. Bối cảnh

ADR-0042 tách local inference thành `providers`, `workers` và `session`. ADR-0040 và ADR-0041 chốt cách ASR pin stream và VAD pin theo VAD Capture Cycle, với điều kiện slot chỉ được dùng lại sau Worker Cleanup Acknowledgement. ADR-0071 đưa Provider Runtime Manager vào, với `logical_view`, quota vật lý và unload có acknowledgement.

Các quyết định đó vẫn đúng. Vấn đề nằm ở hình dạng code sau nhiều phase:

| Module | Dòng (xấp xỉ) | Nhận event | Timeout do ai phát hiện | Session giữ sẵn |
|---|---|---|---|---|
| `workers/vad` | 666 + 123 pool | Đẩy qua `WorkerSupervisor` | Thread supervisor | `VadSessionPool` |
| `workers/asr` | 576 + 175 pool + 228 background | Đẩy qua `WorkerSupervisor` | Thread supervisor (trừ background) | `AsrSessionPool` |
| `workers/tts` | 385 + 333 stream + 185 pool | Kéo: `SpeechOutput` gọi `poll(lease)` | Lời gọi `poll` | Pool thread cố định |
| `workers/llm` | 536 | Tokio, `register_session` | Riêng | Không |
| `workers/speaker.rs` | 208 | Riêng | Riêng | Không |
| `workers/admission` | 149 | — | — | — |
| `workers/supervision` | 211 + 116 | — | — | — |

## 2. Các vấn đề

### P1. ASR và VAD là hai bản sao của cùng một Module (Locality kém)

`asr/mod.rs` và `vad/mod.rs` lặp lại cùng một khung:

- `State { threads, next_lease, slots }`, `Slot { identity, command_tx, state, _permit }`, `SlotState { Active, <chờ có deadline>, Cleaning, Quarantined }`.
- `open_with_permit`/`open_class`: kiểm tra capacity, lấy session từ pool, cấp lease, tạo `sync_channel(command_capacity)`, chạy `NativeThreads::execute`, nhả permit **trước** khi phát event kết thúc bị hoãn.
- `send`: máy trạng thái giữa các lệnh và `SlotState`, ánh xạ `TrySendError`, đánh thức supervisor.
- `register_session`/`unregister_session`/`routes`, `supervise_pending`, `reap_timeouts`, `observe`, `dispatch`, `next_timeout_deadline`.
- `shutdown_acknowledged`, `logical_view`, `readiness`, `health_flags`, `pilot_work_pending`, `wait_pilot_work_idle`, `publish_terminal`.

`asr/pool.rs` và `vad/pool.rs` cũng lặp nhau: `initialize` (open, warmup, kiểm tra kết quả, reset), `take`, `shutdown`, wrapper `RetainedSession` có cờ `reusable`/`reset` và `Drop` trả session về pool hoặc đánh dấu pool unhealthy.

Phép deletion test: gộp phần khung thành một lõi thì độ phức tạp không mất đi mà dồn về một chỗ. Hiện giờ sửa một bug ở ASR thì phải nhớ sửa tương ứng ở VAD, và hai bên đã bắt đầu lệch nhau theo những cách khó thấy:

- VAD `observe` xử lý `ResetDone` (quay về `Active`), ASR thì không có pha quay lại.
- `AsrCommand::Cancel` luôn trả `Some(Cancelled)` (luôn hoãn), còn VAD đi qua `publish_terminal` (chỉ hoãn khi dùng session giữ sẵn).
- Permit của ASR là bắt buộc, của VAD là `Option` (diagnostic không lấy permit).
- Slot `background` của ASR không có deadline do supervisor theo dõi.

Phần thật sự khác nhau giữa hai kind khá nhỏ: tập lệnh, tập event, cách phân loại event, pha nào có deadline, thân vòng lặp worker (`VadRechunker` thuộc về VAD) và vài chính sách slot.

### P2. Interface để lộ lối vào chỉ dành cho test, kèm một ràng buộc thứ tự ngầm

`try_recv`, `recv_timeout`, `reap_timeouts` và `supervise_pending` đều là `pub`. `try_recv` và `recv_timeout` lấy event ra khỏi ingress chung và gọi `observe`, nhưng **không** gọi `dispatch`. Nếu gọi chúng khi `WorkerSupervisor` đang chạy, event bị lấy mất và không bao giờ tới hộp thư của Voice Session. Điều này trái với tinh thần ADR-0042 ("`WorkerSupervisor` là consumer duy nhất của worker event ingress").

Production không gọi chúng. Người dùng là integration test (`tests/worker_runtime.rs`, `tests/worker_runtime_review.rs`, `tests/provider_worker_unload.rs`, `tests/vad_segmentation_correctness.rs`) và `workers/asr/background.rs`, nơi dùng một bản clone có hàng đợi event riêng.

### P3. Supervisor biết cứng từng kind

`WorkerSupervisor` giữ `Vec<Weak<AsrWorkerRuntime>>` và `Vec<Weak<VadWorkerRuntime>>`, có `observe_asr` và `observe_vad`. Thêm một kind có deadline nghĩa là phải sửa supervisor, dù vòng lặp của nó chỉ cần ba thao tác: `supervise_pending`, `next_timeout_deadline`, `attach_supervisor`.

### P4. Thao tác vòng đời bị tách theo từng kind ở caller

Cùng một nhóm thao tác nhưng caller lặp lại theo từng kind:

- `services/provider/runtime/factory/mod.rs`: `observe_*`, cộng dồn `readiness`, gom `health_flags`, `runtimes_for` tạo `logical_view` cho từng kind.
- `providers/runtime_catalog.rs::shutdown_acknowledged`: năm vòng lặp giống nhau.
- `session/actor/pilot.rs`: `pilot_work_pending` và `wait_pilot_work_idle` trên bốn runtime, ở hai chỗ.
- `LoadedVad` bọc VAD runtime, nên caller phải viết `runtime.runtime.…`.

Năm runtime cùng cài một bộ hàm vòng đời với chữ ký gần như giống nhau. Đây là một Seam thật (năm Adapter), nhưng hiện chưa có tên.

### P5. Ma trận constructor che mất hai chế độ hoạt động

Mỗi runtime có từ bốn tới năm constructor: `new`, `try_new`, `new_with_admission`, `try_new_with_admission`, cộng biến thể `*_with_binding` của TTS. Thực ra có hai chế độ khác nhau về ngữ nghĩa:

- **On-demand** (`new*`): không giữ session sẵn, mở `provider.open()` cho mỗi lease, phát event kết thúc ngay từ thread worker. `new` panic khi config sai. Chế độ này dùng trong production ở chế độ triển khai legacy (`app/state.rs`) và cho runtime "unavailable" trong `runtime_catalog.rs`.
- **Retained** (`try_new*`): warmup `max_workers` session lúc khởi tạo, phát event kết thúc **sau** khi thread đã nhả permit (`publish_terminal`), để `Cancel` theo sau bởi `open` không gặp lỗi capacity giả.

Tên constructor không cho thấy khác biệt về thời điểm acknowledgement này.

### P6. TTS dùng mô hình kéo (giữ nguyên trong đợt này)

TTS không nằm dưới supervisor. `TimedOut` và `CleanupTimedOut` chỉ được phát hiện khi `SpeechOutput` gọi `poll`. `cancel_and_detach` sinh một `thread::spawn` cho mỗi lần hủy để tự chờ event kết thúc. Mô hình kéo xuất phát từ ADR-0006 (`SpeechOutput` sở hữu pipeline và gọi `poll`), nên không đổi trong đợt này mà chỉ ghi nhận cho nghiên cứu (ticket 10).

### P7. Điểm nhỏ

- `NativeThreads::can_spawn(_capacity)` không dùng tham số.
- Trong `ProviderRuntimeAdmission`, `Diagnostic` và `Background` được đếm giống hệt nhau (cùng tăng `diagnostic`), chỉ khác ở trường hợp `total == 1`. Ngữ nghĩa này chưa được ghi lại.
- ASR diagnostic chạy `thread::spawn` riêng và dùng `Arc<AsrSessionPool>` làm `AsrProvider`, tức là đi vòng qua slot và `NativeThreads`. VAD diagnostic thì đi qua slot (`open_diagnostic`, `quarantine_diagnostic`). Hai kind xử lý diagnostic không nhất quán (ticket 11).

## 3. Thiết kế đích

### 3.1 Nguyên tắc

1. **Interface công khai của `AsrWorkerRuntime` và `VadWorkerRuntime` không đổi với caller production.** Tên kiểu, enum lệnh và event, các mã lỗi, `open`, `send`, `register_session`, `unregister_session` giữ nguyên. Phần thay đổi nằm phía sau Interface.
2. **Một lõi slot, nhiều kind.** Lõi chung sở hữu toàn bộ invariant của ADR-0040 và ADR-0041. Mỗi kind chỉ khai báo điểm khác biệt qua một Seam nội bộ của `workers`.
3. **Test đi qua cùng Seam với production.** Test điều khiển runtime bằng `register_session` và `supervise_pending`, không lấy event trực tiếp từ ingress.
4. **Không thêm Seam giả định.** Chỉ tạo trait khi có ít nhất hai Adapter thật.

### 3.2 Lõi slot: `SlotRuntime<K>`

Module mới `workers/slot/` là `pub(in crate::workers)`, không lộ ra ngoài crate.

```rust
/// Seam nội bộ: những gì khác nhau giữa các kind worker có pin.
pub(in crate::workers) trait WorkerKind: Send + Sync + 'static {
    type Provider: ?Sized + Send + Sync;
    type Session: ?Sized + Send;
    type Command: Send + 'static;
    type Event: Clone + Send + 'static;

    const THREAD_NAME: &'static str;   // "asr-native", "vad-native"
    const SUBSYSTEM: &'static str;     // "voice.asr", "voice.vad"

    /// Lệnh này hợp lệ ở pha hiện tại không, và chuyển slot sang pha nào.
    fn transition(command: &Self::Command, phase: SlotPhase) -> Transition;
    /// Event này tác động thế nào lên slot.
    fn observe(event: &Self::Event) -> Observation;
    fn identity(event: &Self::Event) -> &WorkerIdentity;
    fn opened(identity: WorkerIdentity) -> Self::Event;
    fn failed(identity: WorkerIdentity) -> Self::Event;
    fn timed_out(purpose: DeadlinePurpose, identity: WorkerIdentity) -> Self::Event;

    /// Thân vòng lặp worker trên thread native. Trả event kết thúc khi worker dừng.
    fn run(
        session: &mut Self::Session,
        identity: &WorkerIdentity,
        commands: &mpsc::Receiver<Self::Command>,
        emit: &mut dyn FnMut(Self::Event) -> bool,
    ) -> Termination<Self::Event>;
}

pub(in crate::workers) enum SlotPhase {
    Active,
    Pending { deadline: Instant, purpose: DeadlinePurpose },
    Quarantined,
}
pub(in crate::workers) enum DeadlinePurpose { Settle, Cleanup }
pub(in crate::workers) enum Transition {
    Reject,                              // UnknownLease
    Keep,                                // ví dụ Push
    Arm(DeadlinePurpose),                // Finish/Reset -> Settle, Cancel/Close -> Cleanup
}
pub(in crate::workers) enum Observation {
    None,
    Settled,                             // VAD ResetDone: Pending(Settle) -> Active
    Released,                            // ASR Final/Failed/Cancelled, VAD Closed/Failed
}
pub(in crate::workers) enum Termination<E> {
    /// Phát ngay từ thread (chỉ hợp lệ khi session được mở theo nhu cầu).
    Immediate(E),
    /// Phát sau khi permit và busy guard đã được nhả.
    Deferred(E),
    /// Ingress đã đóng: không phát gì.
    Silent,
}
```

Ánh xạ kind:

| | ASR | VAD |
|---|---|---|
| `Settle` | `Finish` → chờ `Final`, quá hạn thì `FinalTimedOut` | `Reset` → chờ `ResetDone`, quá hạn thì `ResetTimedOut` |
| `Cleanup` | `Cancel` → chờ `Cancelled`, quá hạn thì `CleanupTimedOut` | `Close` → chờ `Closed`, quá hạn thì `CleanupTimedOut` |
| `Observation::Settled` | không có | `ResetDone` |
| `Observation::Released` | `Final`, `Failed`, `Cancelled` | `Closed`, `Failed` |
| `Reject` | `Push` khi không `Active` | `Push`/`Reset` khi không `Active` |

`SlotRuntime<K>` sở hữu `State`, slots, routes, ingress, waker, `NativeThreads`, `ProviderRuntimeAdmission` và pool tuỳ chọn. Nó cài đặt `open_with(identity, SlotOptions)`, `send`, `register_session`, `unregister_session`, `supervise_pending`, `next_timeout_deadline`, `shutdown_acknowledged`, `logical_view`, `readiness`, `health_flags`, `work_pending`, `wait_idle`.

`SlotOptions` gom các chính sách hiện đang rải rác:

```rust
pub(in crate::workers) struct SlotOptions {
    pub permit: Option<ProviderCapacityPermit>, // None: diagnostic đã được admit bên ngoài
    pub supervised_deadlines: bool,             // false: ASR Background
    pub completed: Option<Arc<AtomicBool>>,     // ASR Background báo hoàn tất native
}
```

`AsrWorkerRuntime` và `VadWorkerRuntime` trở thành newtype mỏng quanh `SlotRuntime<AsrKind>` và `SlotRuntime<VadKind>`, chuyển tiếp các hàm công khai và giữ các phần riêng của kind (ASR: `open_background`, `diagnostic`, `provider`, `adapter`; VAD: `diagnostic`, `open_diagnostic`, `quarantine_diagnostic`).

Các invariant mà lõi phải giữ, trích từ ADR-0040/0041 và code hiện tại:

- **I1.** Slot chỉ được xoá khi nhận `Observation::Released` và slot chưa bị quarantine.
- **I2.** Slot quarantine giữ permit (và capacity) cho tới hết vòng đời process; `shutdown_acknowledged` trả `false` khi còn slot.
- **I3.** Với session giữ sẵn, event kết thúc chỉ được phát sau khi permit của thread và `WorkerBusyGuard` đã được nhả.
- **I4.** Event kết thúc của một identity stale vẫn được `observe` để giải phóng slot, kể cả khi không còn route.
- **I5.** `dispatch` dùng `try_send` vào hộp thư; hộp thư đầy hoặc không có route thì bỏ event, không chặn supervisor.
- **I6.** `send` từ chối lệnh không hợp lệ trước khi đẩy vào kênh, và chỉ đổi pha khi `try_send` thành công.
- **I7.** Slot không có `supervised_deadlines` không bao giờ phát event timeout.
- **I8.** `shutdown_acknowledged` đóng admission trước, chỉ giải phóng pool khi không còn slot, không còn thread và `active_work() == 0`.

### 3.3 Pool giữ sẵn chung: `RetainedPool<S>`

```rust
pub(in crate::workers) trait ResettableSession: Send {
    fn reset(&mut self) -> Result<(), ()>;
}

pub(in crate::workers) struct RetainedPool<S: ?Sized + ResettableSession> { /* sessions, healthy, readiness */ }

impl<S: ?Sized + ResettableSession> RetainedPool<S> {
    pub fn initialize(
        count: usize,
        open: impl FnMut() -> Result<Box<S>, ()>,
        warmup: impl FnMut(&mut S) -> Result<(), ()>,
    ) -> Result<Arc<Self>, ()>;
    pub fn take(self: &Arc<Self>) -> Option<Retained<S>>;
    pub fn readiness(&self) -> NativeReadiness;
    pub fn health_flag(&self) -> Arc<AtomicBool>;
    pub fn shutdown(&self);
}
```

`Retained<S>` giữ cờ `reusable`/`reset` và có `Drop` chung. Mỗi kind chỉ cài `impl AsrSession for Retained<dyn AsrSession>` hoặc `impl VadSession for Retained<dyn VadSession>`, mỗi phương thức gọi qua một helper `track(result)` chung. Hàm kiểm tra warmup (VAD: kiểm tra khoảng mẫu 0..512 và xác suất hữu hạn trong [0, 1]; ASR: text không quá 32 KiB) được truyền vào lúc `initialize`. Log `*_session_pool_degraded` dùng `K::SUBSYSTEM`.

### 3.4 Interface hẹp lại

- Bỏ `try_recv`, `recv_timeout`, `reap_timeouts` khỏi Interface công khai của ASR và VAD. Lõi giữ bản `pub(in crate::workers)` cho `asr/background.rs`.
- `supervise_pending` vẫn công khai và được ghi rõ là cách điều khiển xác định duy nhất ngoài `WorkerSupervisor`. Nó an toàn khi chạy song song với supervisor, vì cả hai đều đi qua `dispatch`.
- Test chuyển sang `register_session(session)` rồi `supervise_pending()` rồi đọc từ hộp thư. Một helper trong harness test cung cấp `next_event(&runtime, &mut rx, timeout)`.

### 3.5 Supervisor tổng quát

```rust
pub(in crate::workers) trait Supervised: Send + Sync {
    fn attach_supervisor(&self, waker: &Arc<SupervisorWaker>);
    fn supervise_pending(&self);
    fn next_timeout_deadline(&self) -> Option<Instant>;
}
```

`WorkerSupervisor` giữ `Vec<Weak<dyn Supervised>>`. `start`, `start_many`, `observe_asr` và `observe_vad` được giữ dưới dạng hàm mỏng để không phải sửa caller, và cùng gọi về `observe(Arc<dyn Supervised>)`.

### 3.6 Vòng đời resident chung

```rust
pub(crate) trait ResidentRuntime: Send + Sync {
    fn readiness(&self) -> NativeReadiness { NativeReadiness::default() }
    fn health_flags(&self) -> Vec<Arc<AtomicBool>>;
    fn work_pending(&self) -> bool;
    fn shutdown_acknowledged(&self) -> bool;
}
```

Trait có năm Adapter: ASR, VAD, TTS, LLM, Speaker. `RuntimeCatalog::residents()` trả `impl Iterator<Item = &dyn ResidentRuntime>`. Các chỗ đổi theo:

- `runtime_catalog.rs::shutdown_acknowledged` gom về `residents().all(...)` nhưng **không short-circuit**: mọi runtime đều phải được gọi để đóng admission.
- `factory/mod.rs` gom `readiness` và `health_flags` qua `residents()`.
- `pilot.rs` dùng một helper `PipelineRuntimes` để kiểm tra `work_pending` và chờ idle.

`logical_view` **không** đưa vào trait, vì TTS cần thêm `binding` và VAD cần `segmenter`/`pre_roll_samples`. Chữ ký khác nhau theo kind là thật, không nên ép chung.

### 3.7 Chế độ constructor tường minh

```rust
pub enum SessionSourcing { OnDemand, Retained }

impl AsrWorkerRuntime {
    pub fn on_demand(provider, config) -> Result<Self, AsrWorkerError>;
    pub(crate) fn retained(provider, config, admission) -> Result<Self, AsrWorkerError>;
}
```

`new`/`try_new` bị xoá ngay vì runtime crate không phải API thư viện công khai. Production call sites truyền lỗi cấu hình lên caller qua `BootstrapError::WorkerRuntime`. TTS vẫn là retained-pool runtime theo ADR-0006; ticket 08 dùng constructor `retained` có tên tường minh cho TTS nhưng không thêm chế độ on-demand.

## 4. Ngoài phạm vi

- Đổi mô hình kéo của TTS hoặc đưa TTS vào supervisor (ADR-0006, ticket nghiên cứu 10).
- Đổi `LlmRuntime` và `SpeakerRuntime` ngoài việc cài `ResidentRuntime`.
- Đổi ngữ nghĩa `ProviderRuntimeAdmission`.
- Đổi protocol V1, hành vi Voice Session hoặc close code.

## 5. Kế hoạch triển khai

| Đợt | Ticket | Kết quả |
|---|---|---|
| A. Khoá hành vi | 01 | Bộ test đặc tả I1–I8 cho ASR và VAD qua Interface |
| B. Interface hẹp | 02, 06, 07, 09 | Bỏ lối vào test; supervisor tổng quát; `ResidentRuntime`; dọn điểm nhỏ |
| C. Lõi chung | 03, 04, 05 | `RetainedPool`, `SlotRuntime<K>`, VAD rồi ASR chuyển sang lõi |
| D. Constructor | 08 | `SessionSourcing` tường minh |
| E. Nghiên cứu | 10, 11 | Quyết định cho TTS supervision và ASR diagnostic |

Thứ tự phụ thuộc: 01 → {02, 03, 07, 09}; {02, 03} → 04 → 05 → {06, 08}. Ticket 06 có thể làm sớm hơn nếu cài `Supervised` cho hai runtime hiện tại.

## 6. Kiểm thử

- Chạy test qua `scripts/agent-test.sh`, test hẹp trước (`targeted worker_runtime vela-server`, `targeted provider_worker_unload vela-server`, `targeted vad vela-server`, `targeted asr vela-server`), sau đó `package vela-server`, cuối cùng `full`.
- Test của lõi dùng một `FakeKind` nội bộ có lệnh `Push/Settle/Close` để kiểm tra I1–I8 mà không cần provider thật. Đây là Seam nội bộ của `workers`, được dùng bởi chính test của module.
- Integration test giữ nguyên kịch bản, chỉ đổi cách lấy event (qua hộp thư).
- Không chạy được test nào thì ghi NOT_RUN, không ghi PASS.

## 7. Rủi ro

| Rủi ro | Giảm thiểu |
|---|---|
| Lệch ngữ nghĩa nhỏ giữa ASR và VAD bị "chuẩn hoá" nhầm khi gộp | Ticket 01 khoá từng điểm lệch ở mục P1 bằng test trước khi gộp |
| Generic làm thông báo lỗi biên dịch khó đọc | `WorkerKind` giữ `pub(in crate::workers)`, newtype giữ Interface cụ thể cho caller |
| `shutdown_acknowledged` short-circuit làm bỏ qua việc đóng admission | Invariant I8 cùng test riêng ở ticket 07 |
| Background ASR dựa vào ingress riêng | Ticket 05 giữ cơ chế clone với ingress riêng và có test riêng |
