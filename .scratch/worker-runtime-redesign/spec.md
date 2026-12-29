# Worker Runtime Redesign

Status: completed; research follow-up tickets 10 and 11 are ready-for-human.

Thiết kế: [docs/adr/0182-workers-capacity-and-admission.md](../../docs/adr/0182-workers-capacity-and-admission.md). ADR: [ADR-0154](../../docs/adr/0182-workers-capacity-and-admission.md) (Proposed). Baseline: `19d985b3`.

## Mục tiêu

Gộp hai bản cài đặt trùng nhau của `AsrWorkerRuntime` và `VadWorkerRuntime` thành một lõi slot chung, thu hẹp Interface công khai của chúng, và cho supervisor cùng các caller vòng đời làm việc qua Seam chung thay vì biết cứng từng kind. Hành vi quan sát được của Voice Session, protocol V1 và Provider Runtime Manager không đổi.

## Không thuộc mục tiêu

- Đổi mô hình kéo của TTS (ADR-0006). Ticket 10 chỉ nghiên cứu.
- Đổi ngữ nghĩa `ProviderRuntimeAdmission`.
- Đổi `LlmRuntime`/`SpeakerRuntime` ngoài việc cài `ResidentRuntime`.

## Invariant phải giữ

Định nghĩa đầy đủ ở mục 3.2 của tài liệu thiết kế.

- **I1** Slot chỉ được xoá khi có event Released và slot chưa quarantine.
- **I2** Slot quarantine giữ permit tới hết process; `shutdown_acknowledged` trả `false` khi còn slot.
- **I3** Với session giữ sẵn, event kết thúc chỉ được phát sau khi permit và busy guard đã nhả.
- **I4** Event kết thúc của identity stale vẫn giải phóng slot, kể cả khi không còn route.
- **I5** `dispatch` không chặn: hộp thư đầy hoặc không có route thì bỏ event.
- **I6** `send` từ chối lệnh sai pha trước khi đẩy vào kênh; chỉ đổi pha khi `try_send` thành công.
- **I7** Slot không có deadline do supervisor theo dõi thì không bao giờ phát event timeout.
- **I8** `shutdown_acknowledged` đóng admission trước, chỉ giải phóng pool khi không còn slot, thread và công việc đang chạy.

## Tickets

| # | Ticket | Đợt | Phụ thuộc | Triage |
|---|---|---|---|---|
| 01 | [Test đặc tả hành vi ASR/VAD](issues/01-characterization-tests.md) | A | — | resolved |
| 02 | [Thu hẹp Interface nhận event](issues/02-narrow-event-interface.md) | B | 01 | resolved |
| 03 | [RetainedPool chung](issues/03-shared-retained-pool.md) | C | 01 | resolved |
| 04 | [Lõi SlotRuntime và chuyển VAD](issues/04-slot-runtime-core-vad.md) | C | 02, 03 | resolved |
| 05 | [Chuyển ASR lên lõi](issues/05-port-asr-to-slot-core.md) | C | 04 | resolved |
| 06 | [Supervisor qua `dyn Supervised`](issues/06-generic-supervisor.md) | B | 01 | resolved |
| 07 | [ResidentRuntime và `RuntimeCatalog::residents`](issues/07-resident-runtime-lifecycle.md) | B | 01 | resolved |
| 08 | [Constructor theo SessionSourcing](issues/08-explicit-session-sourcing.md) | D | 05 | resolved |
| 09 | [Dọn điểm nhỏ](issues/09-small-cleanups.md) | B | — | resolved |
| 10 | [Nghiên cứu: TTS dưới supervisor](issues/10-research-tts-supervision.md) | E | — | ready-for-human |
| 11 | [Nghiên cứu: ASR diagnostic đi vòng qua slot](issues/11-research-asr-diagnostic-slots.md) | E | 05 | ready-for-human |

Ticket 06 làm được ngay trên hai runtime hiện tại; khi ticket 04/05 xong thì `SlotRuntime` cài `Supervised` một lần thay cho hai runtime.

## Gate chung cho mọi ticket code

- Test chạy qua `scripts/agent-test.sh`: test hẹp trước, sau đó `package vela-server`, cuối cùng `full` trước khi resolve.
- `scripts/agent-test.sh check vela-server` sạch; `cargo fmt --all -- --check` (qua `scripts/agent-test.sh run -- ...`) sạch.
- Không có cảnh báo Clippy mới trong phạm vi thay đổi.
- Evidence ghi trong `## Comments` của ticket. Bước không chạy được ghi NOT_RUN, không ghi PASS.
- Mỗi ticket là một commit có phạm vi riêng.

## Evidence

- Integration branch: `feat/worker-runtime-redesign`, final tip `b15e99fc`.
- Code tickets 01–09 are resolved. Research tickets 10/11 remain `ready-for-human` with source-cited answers and follow-up recommendations.
- Final `scripts/agent-test.sh full`: PASS (612s); `cargo fmt --all -- --check` through `scripts/agent-test.sh run --`: PASS; `check vela-server` and ticket-specific targeted/package gates passed.
- Two-axis review against `main`: no remaining spec findings or hard standards breaches. Review fixes are in `207b7edd`; workspace rustfmt baseline cleanup is isolated in `b15e99fc`.
- Clippy `-D warnings` still finds pre-existing diagnostics in unrelated code; no new warning remains in changed worker files.
