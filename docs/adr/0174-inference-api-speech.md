# ADR 0174 — Inference API có speech qua TTS provider của server

Status: Chấp nhận, 2026-12-22. Đã triển khai `wav` và `pcm`; `mp3` chờ chốt bộ mã hóa.
Mở rộng [ADR 0160](0160-inference-api.md): `/v1` không còn chỉ gồm Gateway Model.

## Context

Client bên ngoài muốn đọc văn bản bằng các TTS provider server đang có. `/v1` tới nay chỉ mở Gateway Model và không có `/v1/audio/*`. TTS dùng chung worker với Voice, nên một văn bản dài không được chặn một Voice Session.

## Decision

1. `POST /v1/audio/speech` theo wire format OpenAI. Audio được gửi trong lúc các câu sau còn đang tổng hợp.
2. Mọi TTS provider đang bật được lộ ra với id `tts/<provider key>`. `tts` và `tts-1` là provider TTS mặc định của server.
3. Logic nằm ở `services::inference_api::speech`, sau một hàm `InferenceApi::speak`. Module không nằm trong `crates/llm-gateway`: speech không đi qua gateway và cần runtime, slot và lease của server.
4. Mỗi câu xin một chỗ Background và một worker riêng rồi trả lại. `start_background` từ chối khi sau đó không còn worker rảnh cho Voice, vì pool có thể hẹp hơn quota.
5. Giọng không có trong provider là lỗi 400, không đổi âm thầm sang giọng khác.
6. Status 200 chỉ được gửi sau khi có audio đầu tiên. Lỗi sau đó làm body kết thúc bất thường.
7. Usage ghi thêm `input_characters`; speech không có số token.

## Consequences

- Pool TTS chỉ có một worker thì `/v1/audio/speech` luôn trả 503. Với mặc định (`limits.tts_concurrency = 2`, `workers.tts.max_workers = 2`), toàn server tổng hợp một câu `/v1` tại một thời điểm.
- Audio của `/v1` có thể khựng giữa hai câu khi Voice bận, tối đa 30 giây.
- Client không gửi `response_format` nhận 400, vì mặc định của wire format là `mp3`. Crate dự kiến (`mp3lame-encoder`) theo LGPL-3.0 và link tĩnh, cần xác nhận trước khi dùng.
- Chi tiết: [thiết kế](../inference-api-speech-design.md).
