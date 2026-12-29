# Client Direct Speech: client nhờ server đọc nguyên văn một đoạn text

Status: needs-triage

Liên quan: [ADR 0161](../../docs/adr/0181-turns-speech-output-and-barge-in.md) (quyết định của tính năng này), [ADR 0088](../../docs/adr/0181-turns-speech-output-and-barge-in.md) (đường Direct Speech dùng chung).

## Problem Statement

Một thiết bị hub có màn hình tự giữ Reminder cục bộ. Đến giờ nhắc, nó cần đọc nội dung lời nhắc bằng đúng giọng của agent. Voice Protocol hiện không có message nào cho client nhờ server đọc nguyên văn một đoạn text:

- Admin `/speak` làm được việc này, nhưng thiết bị không giữ credential Admin.
- `listen:detect` có `text` thì đi qua LLM: lời nhắc bị diễn đạt lại, tốn một lượt LLM và lẫn vào lịch sử hội thoại.

## Solution

Thêm message client → server `direct_speech`. Server chuyển text thẳng sang TTS của Effective Session Profile và gửi audio về đúng phiên đó, dùng lại đường Direct Speech hiện có với `SpeechOrigin::ClientDirect`.

```json
{"type":"direct_speech","session_id":"...","request_id":"rem-42","text":"Đến giờ uống thuốc"}
```

Chỉ hoạt động khi phiên đã đàm phán `features.direct_tts=true`. Client luôn nhận một kết quả gắn `request_id`: các frame `tts` của lượt nói kèm `source: "client_direct"`, hoặc một frame từ chối.

```json
{"type":"tts","session_id":"...","state":"result","request_id":"rem-42","source":"client_direct","outcome":"rejected","reason":"session_busy"}
```

## User Stories

1. As a thiết bị hub, I want gửi một đoạn text để server đọc bằng giọng của agent, so that lời nhắc cục bộ nghe giống mọi câu trả lời khác.
2. As a thiết bị hub, I want text được đọc nguyên văn, so that nội dung lời nhắc không bị LLM diễn đạt lại.
3. As a thiết bị hub, I want biết yêu cầu bị từ chối và vì sao, so that tôi thử lại khi phiên rảnh hoặc báo bằng chuông và chữ.
4. As a thiết bị hub, I want ghép được kết quả với yêu cầu bằng `request_id`, so that tôi biết lời nhắc nào đã đọc xong.
5. As a người dùng, I want ngắt lời nhắc bằng giọng nói hoặc `abort` như mọi câu trả lời khác, so that lời nhắc không chặn cuộc trò chuyện.
6. As a người dùng, I want lời nhắc không xuất hiện như một lượt tôi hỏi trong lịch sử hội thoại, so that agent không hiểu nhầm ngữ cảnh.
7. As a người vận hành, I want client và Admin chung một giới hạn tốc độ cho mỗi Device, so that không bên nào làm thiết bị nói liên tục.
8. As a nhà phát triển firmware, I want firmware cũ không gửi message này vẫn chạy như cũ, so that nâng cấp server không làm vỡ thiết bị hiện có.

## Implementation Decisions

- Parse `direct_speech` trong `protocol/client.rs` thành một biến thể `ClientMessage` mới. Thiếu `request_id` hoặc `text`, hoặc sai kiểu: ghi log và bỏ qua (Protocol Fault Boundary). `session_id` lệch phiên: bỏ qua như các message khác.
- `SessionActor` nhận message, kiểm `features.direct_tts`, kiểm giới hạn tốc độ, rồi gọi `admit_direct_speech` với `SpeechOrigin::ClientDirect`.
- Giới hạn 1 giây mỗi Device hiện nằm ở `ActiveDeviceSessions` (`last_speech`). Cần chuyển hoặc chia sẻ để Admin `/speak` và `direct_speech` dùng chung một mốc.
- Lỗi từ `admit_direct_speech` và lỗi feature hoặc tốc độ đều trả một frame `tts` `state: "result"`, `outcome: "rejected"`, `reason` lấy từ `DirectSpeechError::code()`. Frame từ chối đi qua control lane như các frame `tts` khác.
- Không đổi hành vi của Admin `/speak`, Reminder hay tool direct response.

## Testing Decisions

- Parse: message hợp lệ, thiếu `text`, thiếu `request_id`, sai kiểu.
- Actor: phiên có `direct_tts` → lượt nói bắt đầu với `source: "client_direct"` và đúng `request_id`; không có ASR/LLM; Dialogue History không đổi.
- Từ chối: không có `direct_tts`; text rỗng hoặc quá dài; `request_id` sai; phiên đang có turn; hai yêu cầu trong vòng 1 giây; Admin `/speak` rồi client trong vòng 1 giây.
- `abort` trong lúc đang đọc kết thúc lượt với outcome bị huỷ.
- Client không bật `direct_tts` và không gửi message: frame `tts` không đổi so với hiện tại.

## Out of Scope

- Xếp hàng yêu cầu khi phiên bận.
- Giới hạn tốc độ riêng cho client.
- Firmware ESP32 gửi `direct_speech`.
