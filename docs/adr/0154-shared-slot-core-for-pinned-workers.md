# ADR 0154 — Lõi slot chung cho worker ASR và VAD có pin

Status: Accepted, 2026-11-18.
Amends: [ADR 0042](0042-worker-runtime-module-boundaries.md), chỉ về cấu trúc nội bộ của `workers`. Ownership giữa `providers`, `workers` và `session` không đổi.
Keeps: [ADR 0040](0040-asr-worker-pool-stream-pinning.md), [ADR 0041](0041-vad-auto-cycle-reset-barrier.md), [ADR 0006](0006-speech-output-ownership.md), [ADR 0071](0071-versioned-provider-runtime-manager.md).
Design: [worker-runtime-redesign](../worker-runtime-redesign.md). Spec: [worker-runtime-redesign](../../.scratch/worker-runtime-redesign/spec.md).

## Context

`AsrWorkerRuntime` và `VadWorkerRuntime` cài đặt hai lần cùng một cơ chế: cấp lease, máy trạng thái slot, deadline và quarantine, route event theo Voice Session, hoãn event kết thúc tới khi nhả permit, và pool session giữ sẵn. Hai bản đã bắt đầu lệch nhau theo những cách khó thấy. Interface công khai của chúng còn để lộ `try_recv`, `recv_timeout` và `reap_timeouts`; gọi các hàm này khi `WorkerSupervisor` đang chạy sẽ lấy mất event khỏi đường route, trái với ADR-0042. Supervisor và các caller vòng đời (factory, Runtime Catalog, pilot) phải biết cứng từng kind.

## Decision

1. `workers` có một Module nội bộ `SlotRuntime<K: WorkerKind>` sở hữu mọi invariant về slot của ADR-0040 và ADR-0041. `WorkerKind` là Seam nội bộ của `workers` (`pub(in crate::workers)`), khai báo tập lệnh, tập event, chuyển pha, phân loại event và thân vòng lặp worker. ASR và VAD là hai Adapter của Seam này.
2. `AsrWorkerRuntime` và `VadWorkerRuntime` giữ nguyên tên và Interface công khai cho caller production (`open`, `send`, `register_session`, `unregister_session`, enum lệnh, event và lỗi). Chúng là newtype quanh lõi chung.
3. Pool session giữ sẵn dùng chung `RetainedPool<S>`. Kiểm tra warmup là tham số do từng kind truyền vào.
4. `WorkerSupervisor` là driver production; `supervise_pending` là driver xác định duy nhất được công khai cho test. Không còn hàm công khai nào lấy event từ ingress mà bỏ qua `dispatch`. Ngoại lệ duy nhất là `IsolatedIngress`, chỉ được tạo cùng một view tách riêng cho ASR Background; view này không bao giờ được đưa cho supervisor.
5. Supervisor theo dõi `dyn Supervised` thay vì danh sách cứng theo kind. Interface công khai chỉ nhận handle `SupervisedRuntime` (`WorkerSupervisor::start`, `observe`); mỗi runtime tự cấp handle qua `supervised()`.
6. Năm runtime resident (ASR, VAD, TTS, LLM, Speaker) cài `ResidentRuntime` cho readiness, health flags, công việc còn treo và shutdown acknowledgement. `logical_view` vẫn riêng theo kind.
7. TTS giữ mô hình kéo của ADR-0006 trong quyết định này.

## Consequences

- Bug về slot, deadline, quarantine hoặc acknowledgement được sửa một lần cho cả hai kind. Ví dụ: lõi giữ pha `Quarantined` khi nhận lệnh dọn dẹp, nên không lệnh nào đặt lại deadline cho slot đã quarantine. Quarantine nghĩa là dọn dẹp chưa được xác nhận đúng hạn, không phải mất worker: slot và permit được trả khi luồng native của nó thật sự kết thúc (sửa 2026-12-24; trước đó permit bị giữ tới khi restart, nên vài lần dọn dẹp chậm là hết chỗ ASR/VAD). Test của lõi dùng một kind giả nội bộ, không cần provider thật.
- Các điểm lệch hiện có giữa ASR và VAD trở thành khai báo tường minh của kind (`Observation::Settled` chỉ có ở VAD, `supervised_deadlines = false` chỉ có ở ASR Background), không còn nằm rải rác trong code.
- Integration test phải lấy event qua hộp thư của session, giống production.
- Thêm một kind có pin mới chỉ cần cài `WorkerKind`, không phải sửa supervisor.
- Generic làm tăng độ trừu tượng bên trong `workers`; caller ngoài `workers` không thấy điều này.
