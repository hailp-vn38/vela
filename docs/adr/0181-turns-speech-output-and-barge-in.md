# ADR 0181 — Lượt hội thoại, đầu ra giọng nói, ngắt lời và prompt

Status: Chấp nhận, đang áp dụng.
Gom từ: 0006, 0010, 0014, 0018, 0025, 0030, 0031, 0045, 0046, 0084, 0088, 0161.

## Bối cảnh

LLM, TTS, bộ mã hóa và WebSocket chạy lệch nhịp. Người dùng có thể ngắt lời bất kỳ lúc nào, và lịch sử hội thoại không được chứa câu chưa được phát.

## Quyết định

### Định danh và thứ tự

1. Turn ID tăng dần, cấp sau khi câu nói kết thúc và lượt được admit, trước khi ASR hoàn tất. Generation ID là mốc hủy; tăng nó làm mọi payload cũ bị loại.
2. `SpeechOutput` sở hữu TTS, làm sạch văn bản, resample, mã hóa và nhịp phát. Nó không gửi WebSocket.
3. Writer là chủ duy nhất của `tts:start` và `tts:stop`, gửi mỗi loại tối đa một lần cho một lượt, và trả kết quả cuối `Normal` hoặc `Aborted`.
4. `tts:start` chỉ được gửi khi đã có gói audio phát được. Lượt không có audio là lỗi, không phải lượt im lặng.
5. Câu trả lời chỉ vào lịch sử khi writer đóng lượt `Normal`. Đây là xác nhận phía server, không chứng minh client đã phát xong. Kết quả đó được áp dụng trước khi xử lý ý định mới của client.

### Nội dung

6. ASR trả text rỗng là kết thúc im lặng: không gọi LLM, không phải lỗi provider.
7. Vòng LLM có tool được giữ lại tới hết vòng. Vòng có gọi tool thì lời dẫn không được đọc hay hiển thị. Server tổng hợp trước đoạn đầu tiên trong lúc chờ và hủy nó nếu vòng gọi tool. Phát bắt đầu khi đoạn đầu xong và có ít nhất 720 ms audio.
8. Lịch sử giới hạn theo `max_history_messages`. Khi vượt, bỏ nguyên lượt trao đổi cũ nhất, không tách tool call khỏi kết quả của nó, và luôn giữ lượt hiện tại.
9. Mỗi lượt có đúng một System message, dựng từ prompt nền của session và thông tin người nói của lượt đó. Thông tin người nói là dữ liệu có giới hạn trong khối `<speakers_info>`, nói rõ không phải là quyền, không vào lịch sử và không kéo sang lượt sau. Prompt sau khi ghép tối đa 96 KiB.

### Ngắt lời

10. Ngắt lời bằng giọng nói cần đủ: `barge_in.enabled`, `barge_in.trust_client_aec_feature`, client khai báo `features.aec`, và mode Auto hoặc Realtime. Hai cờ config mặc định tắt. Server không tự khử vọng.
11. Manual không ngắt bằng giọng nói. `abort` luôn ngắt được.
12. Khi phát hiện giọng nói: chụp phần âm thanh đã giữ, tăng Generation, hủy lượt cũ, gửi khẩn `tts:stop` nếu đã start, rồi mở ASR cho lượt mới. Không gửi được stop khẩn thì đóng session.

### Direct Speech

13. Direct Speech đọc một đoạn có sẵn, không qua ASR và LLM, không ghi lịch sử, dùng chung `SessionActor → SpeechOutput → writer`. Nguồn gồm tool, Admin, Reminder và client.
14. Client gửi `direct_speech` với `session_id`, `request_id`, `text`. Chỉ cần session đã đàm phán `features.direct_tts`; không có grant riêng. Kết quả hoặc lý do từ chối trả qua frame `tts` `state: "result"`.
15. Text tối đa 1.024 ký tự và 4.096 byte. Admin và client dùng chung giới hạn một lượt mỗi giây cho mỗi Device. Session bận thì từ chối, không xếp hàng.
16. Reminder được miễn giới hạn đó và chờ tới lúc session rảnh, không cắt lời.

## Lựa chọn đã loại

- Phát token đầu tiên ngay cả khi vòng có tool: nhanh hơn nhưng đọc cả lời dẫn sai.
- Kênh thông báo riêng cho Reminder: có hai nơi gửi audio, khó giữ thứ tự và hủy.
- Nhờ LLM đọc lại lời nhắc: chậm, tốn lượt và có thể đổi câu chữ.

## Hệ quả

- Mỗi vòng gọi tool có thể bỏ đi một đoạn TTS.
- Lịch sử không giới hạn theo token; prompt dài phụ thuộc giới hạn của provider.
