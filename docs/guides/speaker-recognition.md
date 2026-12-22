# Nhận dạng người nói (Speaker recognition)

Trạng thái: **`off` và `observe` đã triển khai**. Policy `required` và Independent Confirmation **chưa triển khai** ([ADR 0077](../adr/0077-speaker-v1-authority-and-calibration.md)).

## 1. Nhận dạng người nói dùng để làm gì

Nhận dạng chỉ để **cá nhân hóa**: khi một lượt hội thoại khớp với một Speaker đã đăng ký, server có thể điều chỉnh cách xưng hô trong prompt tạm thời **của lượt đó**. Kết quả không được:

- xác thực Device hoặc người dùng;
- cấp quyền dùng tool hay truy cập dữ liệu riêng;
- lưu hoặc tái dùng sang lượt khác.

Giọng khớp vẫn có thể bị replay hoặc giả bằng giọng tổng hợp. Đừng dựa vào nó cho khóa cửa, dữ liệu riêng hay bất kỳ thao tác nhạy cảm nào.

## 2. Thành phần

- **CAM++ (sherpa-onnx)** là runtime tích hợp sẵn, không phải provider/Template binding. Số luồng: `[runtime.onnx.threads].campplus_sherpa`.
- **Speaker**: hồ sơ người nói, có Voiceprint (embedding đã chuẩn hóa; không lưu waveform).
- **Policy theo Agent**: `off` hoặc `observe`.
- **Candidates**: tập Speaker mà một Agent được phép so khớp (`max_candidates_per_agent`).

## 3. Cấu hình

Ngưỡng giống nhau và độ dài mẫu giọng đặt ở **Hệ thống → Cài đặt hệ thống** → *Nhận diện người nói*, áp dụng ngay. Các giới hạn kỹ thuật nằm trong file:

```toml
[speaker_recognition]
max_speakers = 256
max_candidates_per_agent = 32

[speaker_recognition.observe]
min_clip_ms = 1000
min_speech_ms = 800
max_window_ms = 6000     # Match chỉ đại diện cho cửa sổ tối đa 6 giây
join_timeout_ms = 10000

[speaker_recognition.enrollment]
max_window_ms = 6000
max_open_enrollments = 16
max_audio_body_bytes = 524288

[deployment]
speaker_pilot = false    # true: chỉ một voice pipeline hoạt động toàn process
```

Tham chiếu đầy đủ: [configuration.md](../reference/configuration.md). Client muốn nhận trạng thái Observe gửi `features.speaker_status = true` trong `hello`; frame `speaker` chỉ mang `state`, không có danh tính hay điểm.

## 4. Đăng ký người nói

Hai luồng, đều qua Studio (Speakers → Add Speaker):

| Luồng | Mô tả | Mức tin cậy |
| --- | --- | --- |
| **Full Enrollment** (mặc định) | Tạo hồ sơ, thu các mẫu theo cấu hình server, rồi một mẫu holdout độc lập; chỉ publish voiceprint khi server báo `passed` cho đúng revision | `passed` |
| **Quick Enrollment** | Một mẫu, tạo đúng một voiceprint `pending`; Studio giữ mẫu chuẩn hóa tối đa 10 phút và chỉ commit khi bạn xác nhận; không lưu waveform, giữ tombstone idempotency 24 giờ | `pending` (không bao giờ tự nâng lên `passed`) |

Hồ sơ `pending` có thể chạy lại Full Enrollment sau mà không tạo Speaker thứ hai. Đóng wizard giữa chừng giữ hồ sơ và bản nháp; hủy bản nháp không xóa Speaker.

API tương ứng (xem [admin-api.md](../reference/admin-api.md)): `POST /speakers`, `POST /speakers/captures`, `POST /speakers/from-capture`, `PUT /speakers/{key}/voiceprint`, `POST /speakers/{key}/voiceprint/purge`.

## 5. Bật cho một Agent

1. Tạo Speaker và hoàn tất enrollment.
2. Gán Speaker vào Agent: `PUT /agents/{key}/speakers/{speaker_key}`.
3. Đặt policy: `PUT /agents/{key}/speaker-policy` với `off` hoặc `observe`.
4. (Tùy chọn) Bật `[deployment].speaker_pilot = true` khi chạy thử một thiết bị.

Wizard không tự cấp binding Agent/Template, không bật `required` và không tạo bằng chứng calibration. Đó là các quyết định chính sách tách riêng.

## 6. Giới hạn đã biết

- Một Match chỉ đại diện cho cửa sổ audio tối đa 6 giây, không chứng minh cùng một người nói cả câu; chưa xử lý đổi người giữa câu hoặc nói chồng giọng.
- Không có ngưỡng nào được xác nhận qualified; điều kiện cho `required` (FAR/FRR theo exact binomial, corpus tách phiên) là thiết kế chưa thực hiện.
- Speaker Gate không bảo vệ dữ liệu riêng đã nằm trong persona, prompt hay kết quả tool. Người vận hành chịu trách nhiệm rà soát nguồn context.
- Dialogue History cách ly theo Voice Session; người dùng vẫn có thể tự đọc thông tin riêng ra giọng nói.

## 7. Quyền riêng tư

Server không lưu waveform của enrollment sau khi chuẩn hóa; voiceprint là dữ liệu sinh trắc, nên bảo vệ database và backup như dữ liệu nhạy cảm, và xóa bằng `voiceprint/purge` khi người dùng yêu cầu. Xem [security-hardening](../operations/security-hardening.md).

## Tham khảo

[ADR 0012](../adr/0012-quick-speaker-enrollment.md) · [ADR 0077](../adr/0077-speaker-v1-authority-and-calibration.md) · [ADR 0082](../adr/0082-unified-speaker-enrollment-default.md)
