# WS Voice redesign

Nguồn: [docs/ws-voice-flow-design-review.md](../../docs/ws-voice-flow-design-review.md).
Branch: `feat/ws-voice-redesign`.

## Mục tiêu

Làm sâu flow WebSocket Voice mà **không đổi hành vi giao thức**:

- vòng đời phiên và teardown có một chủ (module `VoiceSession`);
- `SessionActor` dựng qua một giá trị `SessionSpec`, không qua chuỗi `with_*`;
- seam actor ↔ writer có hai adapter thật (writer WS và `FakeWriter`), không còn hook test trong production;
- logic delivery/capture/LLM round tách thành module trả kết quả;
- vòng `run` không thức mỗi 1 ms;
- downlink JSON có kiểu (`ServerMessage`).

## Bất biến phải giữ

- V1: mỗi turn đóng bằng đúng một `WriterEvent::TurnClosed`; outcome đã báo được áp dụng trước intent client mới.
- V2: writer là nơi duy nhất gọi `send`; ưu tiên `urgent > control > audio`.
- V3: thứ tự teardown: unregister → actor kết thúc → reminder worker → đóng lanes → thả `writer_shutdown_tx` → writer kết thúc → thả drain registration.
- V4: wire format client nhận được không đổi byte (trừ thứ tự key JSON nếu không có test phụ thuộc).
- V5: thứ tự drain trong một bước actor giữ nguyên như `drain_provider_events` hiện tại.

## Kiểm thử

Mỗi ticket chạy `scripts/agent-test.sh targeted <filter>` trước, rồi `scripts/agent-test.sh package` trước khi đóng ticket.
