# 06: Nghiệm thu Device Presence trên phần cứng thật

**What to build:** Bằng chứng trên một Device thật và broker thật rằng bốn giá trị presence xuất hiện đúng lúc trên giao diện quản trị.

**Blocked by:** 02: Admin web hiển thị Device Presence; 04: Server nhận Presence Beat; 05: Firmware gửi Presence Beat.

Status: ready-for-human

Spec: [device-presence](../spec.md)

- [ ] Device khởi động, nối Device Push Channel: giao diện hiện "Sẵn sàng" trong vòng một chu kỳ.
- [ ] Gọi wake word: giao diện hiện "Đang trong phiên"; đóng phiên: quay lại "Sẵn sàng" mà không qua "Mất kết nối".
- [ ] Rút điện Device: giao diện hiện "Mất kết nối" sau tối đa 2,5 chu kỳ, và "thấy lần cuối" khớp lúc rút điện.
- [ ] Cắm điện lại: quay về "Sẵn sàng" mà không cần thao tác trên server.
- [ ] Khởi động lại server khi Device đang rảnh: giao diện hiện "Chưa rõ" rồi "Sẵn sàng" trong vòng một chu kỳ; "thấy lần cuối" không bị xoá.
- [ ] Dừng broker khi Device đang rảnh: giao diện hiện "Chưa rõ", không phải "Mất kết nối". Bật lại broker: quay về "Sẵn sàng".
- [ ] Device chạy firmware cũ (không gửi Presence Beat): hiện "Chưa rõ" lúc rảnh và "Đang trong phiên" khi trò chuyện.
- [ ] Reminder đến hạn trên Device đang "Sẵn sàng" vẫn phát đúng như trước tính năng này.
- [ ] Wake word và chất lượng thoại không đổi trong 30 phút Device giữ kênh và gửi nhịp.
- [ ] Đặt `presence_interval_seconds = 0`: Device không còn gửi nhịp sau lần OTA kế tiếp, Wake Signal vẫn hoạt động.
- [ ] Lưu log firmware và log server của các bước trên vào Comments.

## Comments
