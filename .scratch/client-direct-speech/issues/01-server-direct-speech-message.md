# 01: Message `direct_speech` từ client vào đường Direct Speech

**What to build:** Client đã bật `features.direct_tts` gửi `{"type":"direct_speech","session_id","request_id","text"}`; server đọc nguyên văn text bằng TTS của phiên, gửi audio về đúng phiên, và luôn trả kết quả gắn `request_id`.

**Blocked by:** không.

Status: ready-for-human

Spec: [client-direct-speech](../spec.md)

- [x] Chuyển ADR 0161 sang Accepted.
- [x] `protocol/client.rs`: thêm biến thể `ClientMessage` cho `direct_speech`; message sai cấu trúc trả `Unknown` theo Protocol Fault Boundary. Test parse.
- [x] `SessionActor` (ingress): nhận message khi `session_id` khớp; kiểm `features.direct_tts`, giới hạn tốc độ, rồi gọi `admit_direct_speech` với `SpeechOrigin::ClientDirect`.
- [x] Giới hạn 1 giây mỗi Device dùng chung giữa Admin `/speak` và `direct_speech` trong `ActiveDeviceSessions`.
- [x] Từ chối trả frame `tts` `state: "result"`, `outcome: "rejected"`, `reason` = `DirectSpeechError::code()`, kèm `request_id` và `source: "client_direct"`.
- [x] Lượt được chấp nhận phát frame `tts` có metadata `client_direct` và kết thúc bằng `tts` `result` như Admin Direct Speech.
- [x] Không có ASR/LLM, không đổi Dialogue History, không ghi Persistent Transcript.
- [x] Test actor theo các mục Testing Decisions: parse/schema, feature, text/request id validation, admission, shared rate limit, session busy và abort.
- [x] Cập nhật `docs/flows/01-websocket.md` và ADR 0161.
- [x] Chạy test mục tiêu qua `scripts/agent-test.sh`.

## Comments
