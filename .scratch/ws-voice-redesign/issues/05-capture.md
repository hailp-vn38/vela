# 05 — Tách Capture khỏi on_binary

Status: resolved
Type: task
Blocked by: 04

## Bối cảnh
Review mục 3.3.

## Việc cần làm
- Gom decoder/manual capture/VAD cycle/retention vào module Capture với `push(payload) -> CaptureStep`.

## Xong khi
`on_binary` chỉ điều phối; vad/protocol_listen/manual_stt tests xanh.

## Comments

- Xong, phạm vi là chu kỳ VAD. `session/actor/vad_capture.rs` chứa `VadCapture`, gom 8 field trước đây nằm rải trong 6 file: lease, chu kỳ armed, chu kỳ pending, bộ đếm, segmenter, retention, pre-roll và `reset_pending`.
  - Interface: `opened`, `closed`, `armed`, `reset`, `acknowledges_reset`/`complete_reset`, `retained_from`, `clear_utterance`, `disarm`, `forget_worker`/`reconfigure` (dùng cho Template switch).
  - Có 3 unit test không cần actor.
  - `on_binary` giờ chỉ gọi `self.vad.armed()` thay cho ba lần kiểm tra lồng nhau.
- Không đưa `manual_capture`, `uplink_decoder` và `asr_stream` vào module này. Chúng gắn với ASR và turn, không thuộc chu kỳ VAD.
- Package test PASS.
