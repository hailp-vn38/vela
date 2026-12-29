# ADR 0191 — Nhận dạng người nói chỉ để gợi ý

Status: Chấp nhận, đang áp dụng cho `off` và `observe`. `required` chưa có trong code.
Gom từ: 0012-quick-speaker-enrollment, 0077, 0079, 0080, 0081, 0082.

## Quyết định

1. Chính sách của Agent là `off` hoặc `observe`. `observe` chỉ giúp xưng hô trong lượt hiện tại. Nó không xác thực thiết bị, không cấp quyền tool hay dữ liệu, và kết quả không được lưu hay dùng cho lượt sau.
2. Đăng ký giọng bằng một lần thu: server giữ embedding tạm tối đa 10 phút, rồi tạo Speaker khi người vận hành xác nhận. Bản ghi âm không bao giờ được lưu. Mẫu giọng này ở trạng thái `pending`.
3. Phiên bản model được kiểm tra lại lúc xác nhận, và gửi lại cùng một lần thu không tạo Speaker thứ hai.
4. Khi bật `[deployment].speaker_pilot`, chỉ một session được chạy pipeline thoại tại một thời điểm. Client có `features.pipeline_status` nhận trạng thái bận; client cũ bị đóng 1013.

## Chưa có trong code

- Chính sách `required`: từ chối lượt khi giọng không khớp.
- Đăng ký đầy đủ nhiều mẫu với mẫu đối chứng, và trạng thái `passed`.
- Catalog hiệu chỉnh và chứng nhận theo đúng tập ứng viên. Các bảng `speaker_calibration_*`, `speaker_enrollment_*` có trong database, nhưng ngoài sao lưu thì chưa có luồng nào dùng.

Khi làm `required`, giữ ba nguyên tắc: xác minh lại ở từng lượt, thao tác nhạy cảm cần xác nhận độc lập vì giọng có thể bị phát lại, và ngoài phạm vi đã chứng nhận thì từ chối chứ không tự hạ xuống `observe`.

## Hệ quả

- Nhận nhầm người chỉ làm sai cách xưng hô.
