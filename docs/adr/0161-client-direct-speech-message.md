# ADR 0161 — Client yêu cầu Direct Speech qua message `direct_speech`

Status: Accepted, 2026-11-23.
Extends: [ADR 0088](0088-shared-session-direct-speech.md) (Direct Speech dùng chung Voice Session và SpeechOutput).
Keeps: [ADR 0031](0031-tts-start-means-playable-audio.md) (`tts:start` nghĩa là đã có audio phát được), [ADR 0032](0032-protocol-fault-boundary.md) (Protocol Fault Boundary).

## Context

Một Voice Protocol Client có thể tự giữ lời nhắc, hẹn giờ và các nội dung cần đọc lên, ví dụ thiết bị hub có màn hình giữ Reminder cục bộ. Client cần server đọc **nguyên văn** một đoạn văn bản bằng giọng TTS của Effective Session Profile, không qua ASR hay LLM.

Hiện chưa có đường nào cho việc này:

- Direct Speech (ADR 0088) chỉ được kích hoạt từ Admin `/speak`, tool direct response và Reminder của server. `SpeechOrigin::ClientDirect` đã có trong enum và trong metadata `source: "client_direct"`, nhưng không message nào của client tạo ra nó.
- `listen:detect` với `text` là một lượt nói đã gõ sẵn: server chạy LLM, nội dung có thể bị diễn đạt lại, tốn một lượt LLM và đi vào lịch sử hội thoại.

## Decision

1. **Thêm message client → server `direct_speech`:**

   ```json
   {"type":"direct_speech","session_id":"...","request_id":"rem-42","text":"Đến giờ uống thuốc"}
   ```

   Tên theo vai trò (Direct Speech), không theo vendor hay thiết bị.

2. **Chỉ chấp nhận khi phiên đã đàm phán `features.direct_tts=true`.** Feature này đã có; trước đây nó chỉ bật metadata Direct Speech trên `tts` start/stop. Không thêm feature mới.

3. **Đi thẳng vào `SessionActor`, dùng lại đường Direct Speech hiện có** với `SpeechOrigin::ClientDirect`: `SessionActor → SpeechOutput → TTS Worker → Opus → WebSocket Writer`. Không định tuyến qua `ActiveDeviceSessions` vì message đến từ chính phiên đó; actor chỉ dùng `ActiveDeviceSessions::admit_rate_limited_speech` để chia sẻ bộ đếm tốc độ của Device (mục 4).

4. **Cùng quy tắc như Admin Direct Speech:**
   - Cùng kiểm tra `validate_direct_speech`: `request_id` 1–128 ký tự `[A-Za-z0-9_.:-]`; `text` không rỗng, tối đa 1.024 ký tự và 4.096 byte, không có ký tự điều khiển ngoài `\n` và `\t`.
   - Cùng giới hạn tốc độ 1 giây mỗi Device, **dùng chung một bộ đếm** với Admin `/speak`. Kiểm tra nội dung chạy trước giới hạn tốc độ, nên text sai luôn nhận `invalid_text`; chỉ lượt được chấp nhận mới ghi mốc thời gian.
   - Phiên bận (đang có turn, đang nghe ở manual mode, đang nói…) thì **từ chối, không xếp hàng**. Client tự thử lại.
   - Không chạy ASR/LLM, không commit user text, không thêm Dialogue History, không ghi vào Persistent Transcript.
   - `abort` và barge-in huỷ lượt này như mọi lượt Direct Speech khác.

5. **Client nhận được kết quả gắn `request_id`** cho mọi message thuộc phiên của nó. Message mang `session_id` của phiên khác bị bỏ qua như mọi command V1 khác. Nếu control lane không gửi được frame từ chối, server ghi log cảnh báo; client tự thử lại khi hết chờ:
   - Chấp nhận: các frame `tts` bình thường (`start`, `sentence_start`, `stop`) mang `request_id` và `source: "client_direct"`; kết thúc bằng `tts` `state: "result"` với `outcome` của lượt nói.
   - Từ chối: một frame `tts` `state: "result"`, `outcome: "rejected"`, `reason` là mã của `DirectSpeechError` (`unsupported_feature`, `invalid_text`, `invalid_request_id`, `session_busy`, `rate_limited`, `tts_unavailable`, `capacity_reached`, `shutting_down`).

6. **Theo Protocol Fault Boundary:** `direct_speech` sai cấu trúc (thiếu `text` hoặc `request_id`, sai kiểu) được ghi log và bỏ qua như mọi application message lỗi khác. Message đúng cấu trúc nhưng không hợp lệ theo mục 4 thì nhận frame từ chối.

## Considered Options

- **`listen:detect` kèm tiền tố trong text**, prompt dặn LLM nhắc lại: không sửa server, nhưng nội dung đi qua LLM (diễn đạt lại, trễ, tốn lượt) và lẫn vào lịch sử hội thoại.
- **TTS cục bộ trên client:** không phụ thuộc server, nhưng giọng khác với giọng của agent, và thiết bị nhỏ phải gánh model TTS.
- **Dùng Reminder của server:** server có sẵn Direct Speech cho Reminder, nhưng nội dung Reminder không xuống thiết bị (snapshot chỉ có `id`, `due_at_ms`, `revision`), nên thiết bị có màn hình không hiển thị được lời nhắc.
- **Client gọi Admin `/speak` qua HTTP:** thiết bị phải giữ credential Admin.

## Consequences

- Client đã bật `direct_tts` có thể yêu cầu đọc văn bản tuỳ ý trên chính phiên của nó. Không mở thêm quyền với Device khác.
- Admin `/speak` và client dùng chung giới hạn 1 giây, nên một bên có thể làm bên kia nhận `rate_limited`.
- Client cũ không gửi message này nên không bị ảnh hưởng.
- Contract giao thức của message nằm trong [Flow 01 — WebSocket](../flows/01-websocket.md), tài liệu giao thức client → server duy nhất của repo.
