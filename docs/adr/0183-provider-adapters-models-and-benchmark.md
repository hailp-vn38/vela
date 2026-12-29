# ADR 0183 — Provider adapter, model local, provider mặc định và benchmark

Status: Chấp nhận, đang áp dụng.
Gom từ: 0003, 0027, 0039, 0043, 0044, 0047, 0062, 0068, 0076, 0086, 0147, 0159, 0171.

## Quyết định

### Adapter

1. VAD, ASR, LLM và TTS là trait ổn định. JSON và kiểu của vendor không ra khỏi adapter.
2. Adapter được biên dịch vào binary. Mỗi adapter có một `ProviderAdapterRegistration`, nguồn chung cho descriptor, factory, kiểm tra config, credential, runtime local, health probe và quy tắc TTS. Không có plugin, không `dlopen`. Speaker dùng registration riêng.
3. VAD và ASR local chạy trong process, không có sidecar Python.
4. `config_json` của provider là config có kiểu, không chứa credential. Kiểm tra theo thứ tự: kích thước 64 KiB, JSON, độ sâu và số nút, danh sách khóa cấm, rồi kiểu của adapter. Credential nhập riêng ([ADR 0192](0192-database-secrets-privacy-and-backup.md)).

### Provider và mặc định

5. Provider chỉ nằm trong database, quản lý trên Admin web. File config của server còn `[providers]` hoặc `[provider_defaults]` thì server báo lỗi và dừng. Không còn nguồn `config:`.
6. Bảng `server_provider_defaults` giữ một mặc định cho mỗi loại `vad`, `asr`, `llm`, `tts`. Mặc định dùng cho Agent không có Template và cho loại mà Template để trống. Không tắt hoặc xóa được provider đang là mặc định.
7. Binding của Template trỏ tới provider trong database, hoặc tới model Gateway cho LLM. Binding tường minh mà không dùng được thì không rơi về mặc định.
8. Vision dùng runtime LLM đã nạp đầu tiên có tag `vision`; không có mặc định riêng.

### Model local

9. Mỗi adapter local khai báo một gói model ở `models/<dir>`, URL và revision cố định. Ổ đĩa là nguồn sự thật: đủ file là đã cài.
10. Server không tự tải model. Admin tải, hủy và xóa gói trên web; mỗi gói một job tải, trạng thái job chỉ trong RAM. Xóa bị chặn khi còn provider dùng.
11. Thiếu gói thì tạo provider trả `409 model_not_installed`, còn dựng runtime báo `ArtifactsNotReady`. Server vẫn khởi động.
12. Tải vào `.part` rồi đổi tên nguyên tử. Không có checksum; runtime nạp model sẽ báo hỏng.

### Benchmark và qualification

13. Module `benchmark` dùng chung cho TTS (`provider`, `delivery`), ASR, VAD và LLM: `prepare`, chạy làm nóng, đo, xuất report có schema. Đây là nơi duy nhất còn đọc `[providers]` từ file riêng và tự tải model qua `prepare_models`.
14. TTS `provider` đo tới PCM cuối; `delivery` đo tới gói Opus cuối.
15. Feature `qualification-providers` biên dịch adapter tất định vào đúng binary server để kiểm tra đường chạy thật. Bản phát hành không chứa chúng.

## Lựa chọn đã loại

- Manifest và SHA-256 cho model: đọc lại hàng gigabyte mỗi lần nạp mà chỉ phát hiện lỗi tải, vốn đã được đổi tên nguyên tử chặn.
- Tải model lúc start: khởi động chậm và phụ thuộc mạng.

## Hệ quả

- Cài mới với database trống vẫn chạy, nhưng Voice trả 503 tới khi có model, provider và mặc định.
- Thêm adapter cần build lại.
