# Voice Admission Wait

Status: resolved. All six tickets implemented and accepted.

Thiết kế: [docs/adr/0182-workers-capacity-and-admission.md](../../docs/adr/0182-workers-capacity-and-admission.md). ADR: [ADR-0155](../../docs/adr/0182-workers-capacity-and-admission.md) (Accepted, sửa một phần ADR-0009). Thuật ngữ: `CONTEXT.md` (Provider Capacity, Workload Class, Reserved Voice Capacity, Admission Wait, Capacity Refusal).

## Mục tiêu

Khi Provider Capacity hết, việc bắt đầu một LLM Operation và việc lấy TTS stream cho Speech Segment đầu tiên của một Generation được chờ, theo thứ tự đến, tới `limits.voice_admission_wait_ms` (mặc định 1000 ms) thay vì bị từ chối ngay. Đồng thời sửa lỗi TTS xin permit cho từng Speech Segment trong khi worker bị bind suốt stream.

## Không thuộc mục tiêu

- Admission Wait cho ASR, VAD, Speaker, Diagnostic, Background.
- Báo cho thiết bị biết đang chờ; wire protocol không đổi.
- Đổi Active Turn Limiter.
- Đổi mặc định `workers.tts.replicas`.

## Invariant phải giữ

- **W1** Voice operation được admit khi mọi quota của nó còn chỗ và không có Admission Wait nào bắt đầu trước nó trên một quota dùng chung.
- **W2** Khi một quota có Admission Wait đang chờ, Diagnostic và Background trên quota đó bị từ chối.
- **W3** Admission Wait không bao giờ vượt hạn của nó; hết hạn là Capacity Refusal.
- **W4** Drop một Admission Wait gỡ nó khỏi hàng ngay, không phát Capacity Refusal.
- **W5** Admission đóng thì mọi Admission Wait đang chờ kết thúc là Capacity Refusal ở lượt poll kế tiếp.
- **W6** `voice_admission_wait_ms = 0` cho đúng hành vi ADR-0009: không có Admission Wait nào được tạo.
- **W7** Một TTS stream giữ đúng một permit Voice từ Speech Segment đầu tiên tới khi worker của nó được nhả; các segment sau không xin capacity.
- **W8** SessionActor không bao giờ block để chờ capacity.

## Tickets

| # | Ticket | Phụ thuộc | Status |
|---|---|---|---|
| 04 | [TTS giữ permit cho cả stream](issues/04-tts-stream-permit.md) | — | resolved |
| 01 | [Test đặc tả hàng đợi admission](issues/01-admission-wait-characterization.md) | — | resolved |
| 02 | [Hàng đợi Voice trong `ProviderRuntimeAdmission`](issues/02-admission-wait-queue.md) | 01 | resolved |
| 03 | [Config `limits.voice_admission_wait_ms`](issues/03-voice-admission-wait-config.md) | — | resolved |
| 05 | [SessionActor dùng Admission Wait cho LLM và TTS](issues/05-session-admission-wait.md) | 02, 03, 04 | resolved |
| 06 | [Log và histogram `waited_ms`](issues/06-admission-wait-observability.md) | 05 | resolved |

Số ticket giữ đúng bảng ở mục 6 của tài liệu thiết kế. Ticket 04 là bản sửa lỗi độc lập: nó đúng cả khi không có Admission Wait, nên được làm và merge trước. Ticket 01 và 03 làm song song được.

## Gate chung cho mọi ticket code

- Test chạy qua `scripts/agent-test.sh`: test hẹp trước, sau đó `package vela-server`, cuối cùng `full` trước khi resolve.
- `scripts/agent-test.sh check vela-server` sạch; `cargo fmt --all -- --check` (qua `scripts/agent-test.sh run -- ...`) sạch.
- `cargo clippy -p vela-server --all-targets -- -D warnings` (qua `scripts/agent-test.sh run -- ...`) sạch.
- Test liên quan thời gian dùng `Instant` do test truyền vào, không `sleep` thật để chờ hạn.
- Evidence ghi trong `## Comments` của ticket. Bước không chạy được ghi NOT_RUN, không ghi PASS.
- Mỗi ticket là một commit có phạm vi riêng.
