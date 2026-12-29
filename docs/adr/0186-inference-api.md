# ADR 0186 — Inference API: `/v1` cho client ngoài

Status: Chấp nhận, đang áp dụng. `mp3` cho speech chưa làm.
Gom từ: 0160, 0174.

## Quyết định

1. Tên tính năng là Inference API, theo vai trò. Tên vendor chỉ có ở tầng dịch wire format.
2. Mount tại `/v1`, bật bằng `features.inference_api` trên Admin web, mặc định tắt. Không có CORS vì client là server.
3. Các route: `POST /chat/completions`, `POST /responses` (không lưu trạng thái; từ chối `previous_response_id` và `store: true`), `POST /audio/speech`, `GET /models`, `GET /models/{id}`.
4. Credential riêng, dạng `vela-sk-…`, chỉ hiện một lần. Database lưu SHA-256 và tiền tố. Key bị tắt hoặc thu hồi mất hiệu lực từ request kế tiếp. Key có quyền trên mọi model được lộ, chưa có giới hạn theo key.
5. Model được gọi bằng model ref của gateway ([ADR 0185](0185-llm-gateway-limits-and-usage.md)) hoặc alias do Admin đặt. Một alias trỏ tới một model. Không failover giữa các model.
6. `InferenceApi` sở hữu xác thực, tra model, lease và usage. Handler chỉ dịch định dạng.
7. Lỗi trước byte đầu là HTTP status với body lỗi. Lỗi sau đó nằm trong stream.
8. Usage theo key nằm ở `inference_api_usage_hourly`.

### Speech

9. Mọi TTS provider đang bật có id `tts/<khóa provider>`. `tts` và `tts-1` là TTS mặc định của server.
10. Định dạng hỗ trợ là `wav` và `pcm`. Không gửi `response_format` thì nhận 400, vì wire format mặc định là `mp3`.
11. Mỗi câu xin một chỗ Background rồi trả lại. Bị từ chối khi sau đó Voice không còn worker rảnh.
12. Giọng không tồn tại là lỗi 400. Status 200 chỉ gửi sau khi có audio đầu tiên.

## Lựa chọn đã loại

- Dùng lại Admin Web Token: lộ token của script là lộ quyền quản trị.
- Responses có trạng thái: phải lưu nội dung hội thoại, trái với nguyên tắc chỉ giữ metadata.

## Hệ quả

- Pool TTS một worker thì `/audio/speech` luôn trả 503.
- Audio có thể khựng giữa hai câu khi Voice đang bận.
