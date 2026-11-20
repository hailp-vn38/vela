# 04 — Tách TurnDelivery trả OutboundMessage

Status: resolved
Type: task
Blocked by: 03

## Bối cảnh
Review mục 3.3 (module đầu tiên). `drain_speech_output_at` tự try_send vào lane ở 5 chỗ.

## Việc cần làm
- Logic chuyển `SpeechOutputEvent` → `OutboundMessage` thành hàm trả kết quả; actor có một chỗ đẩy lane và một chính sách khi đầy.

## Xong khi
Mọi try_send của delivery đi qua một hàm; speechoutput tests xanh.

## Comments

- Xong theo phạm vi thu hẹp. `drain_speech_output_at` chỉ còn poll và dispatch. Mỗi `SpeechOutputEvent` có một handler trả `ControlFlow` (`on_segment_ready`, `on_speech_started`, `on_audio_packet`, `on_speech_drained`). `delivering_turn()` gom ba chỗ lặp lại kiểu "không có turn thì fail delivery".
- Không gom về một chính sách khi lane đầy, vì đọc kỹ thì ba chính sách khác nhau là có chủ đích: audio đầy thì giữ packet, control đầy thì fail delivery, `FinishTurn` đầy thì fail_closed. Chưa tách struct `TurnDelivery` riêng vì state của nó còn dính với `cancel_speech_delivery`, `on_writer_event` và tool round. Có thể làm sau ticket 06.
