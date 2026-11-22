# 01: Message `direct_speech` từ client vào đường Direct Speech

**What to build:** Client đã bật `features.direct_tts` gửi `{"type":"direct_speech","session_id","request_id","text"}`; server đọc nguyên văn text bằng TTS của phiên, gửi audio về đúng phiên, và luôn trả kết quả gắn `request_id`.

**Blocked by:** không.

Status: needs-triage

Spec: [client-direct-speech](../spec.md)

- [ ] Chuyển ADR 0161 sang Accepted khi được duyệt.
- [ ] `protocol/client.rs`: thêm biến thể `ClientMessage` cho `direct_speech`; message sai cấu trúc trả `Unknown` hoặc lỗi parse theo Protocol Fault Boundary. Test parse.
- [ ] `SessionActor` (ingress): nhận message khi `session_id` khớp; kiểm `features.direct_tts`, giới hạn tốc độ, rồi gọi `admit_direct_speech` với `SpeechOrigin::ClientDirect`.
- [ ] Giới hạn 1 giây mỗi Device dùng chung giữa Admin `/speak` và `direct_speech` (hiện nằm ở `ActiveDeviceSessions::speak`).
- [ ] Từ chối trả frame `tts` `state: "result"`, `outcome: "rejected"`, `reason` = `DirectSpeechError::code()`, kèm `request_id` và `source: "client_direct"`.
- [ ] Lượt được chấp nhận phát frame `tts` có metadata `client_direct` và kết thúc bằng `tts` `result` như Admin Direct Speech.
- [ ] Không có ASR/LLM, không đổi Dialogue History, không ghi Persistent Transcript.
- [ ] Test actor theo mục Testing Decisions của spec.
- [ ] Cập nhật `docs/flows/01-websocket.md` (bảng message client → server) và tài liệu giao thức liên quan.
- [ ] Chạy qua `scripts/agent-test.sh`, test mục tiêu trước.

## Comments
