# Inference API: các vấn đề chưa giải quyết

Tài liệu này liệt kê những việc còn mở sau khi hoàn tất 12 ticket của spec [Inference API](spec.md) và review code. Mỗi mục ghi rõ mức độ, trạng thái và việc cần làm. Khi một mục được xử lý, cập nhật trạng thái tại đây thay vì xoá.

Mức độ:
- **Chặn release**: sai với spec hoặc chưa kiểm chứng một invariant.
- **Nên sửa**: không sai hành vi nhưng lệch spec hoặc để lại rủi ro.
- **Ghi nhận**: quyết định đã chọn, cần biết khi vận hành.

## 1. Chưa kiểm chứng end-to-end với OpenAI SDK trên server thật (chặn release)

Ticket 12 chưa chạy được kiểm tra toàn luồng. Nguyên nhân: server thật cần tải khoảng 800 MB model giọng nói khi khởi động, và máy này chưa có LLM Gateway account hoặc upstream. Các hành vi sau hiện chỉ được kiểm bằng test Rust trong process, chưa qua HTTP với SDK thật:

- `models.list` và `models.retrieve`.
- Chat Completions stream và không stream, có tool call round-trip.
- Responses stream và không stream.
- `401` khi key sai hoặc đã thu hồi, từ request kế tiếp (C4).
- `404` và `400` qua SDK.
- Usage đúng một lần (C2) và secret chỉ hiện một lần (C7) qua HTTP.

Việc cần làm: chuẩn bị upstream (gateway account hoặc fake provider có sẵn trong repo) và chạy lại các bước này với `openai` Python và Node. Ghi kết quả từng mục vào đây.

## 2. Mapping lỗi hết lease sang 429 (đã sửa)

Spec: "Pool hết lease/rate limit → 429 `rate_limited`". `RuntimeError::Busy` (pool bận, hết lease) nay trả 429 `rate_limited`, không có `Retry-After` vì không biết trước. `Timeout`, `MemoryPressure` và các lỗi runtime khác vẫn trả 503 `model_unavailable`. Test: `busy_runtime_maps_to_rate_limited_and_other_runtime_errors_to_unavailable`. Quyết định `Timeout` → 503 là phán đoán, có thể đổi nếu spec muốn khác.

## 3. Thiếu test theo mã cho C6 (đã sửa)

Đã thêm `c6_override_is_clamped_to_pool_bounds` trong `providers/llm/tests.rs`: kiểm tra clamp `max_tokens`, `temperature`, `reasoning_effort`, và không override thì hành vi giữ nguyên. Test này pass ngay lần chạy đầu vì logic clamp đã có sẵn, nên nó ghim hành vi hơn là đi từ đỏ sang xanh.

## 4. Nút "Tạo key" ở trang Tổng quan không mở modal (đã sửa)

Đã tách modal tạo key thành `pages/inference-api/CreateKeyModal.vue`, dùng chung cho trang Keys và Tổng quan. Nút "Tạo key" ở Tổng quan mở modal, hiện `SecretRevealModal` khi thành công, rồi chuyển sang Keys khi đóng modal secret.

## 5. Chú thích có tên OpenAI ngoài lớp wire format (đã sửa)

Hai chú thích trong `app/inference_api/error.rs` và `app/inference_api/mod.rs` đã được viết lại không có tên vendor.

## 6. ADR 0160 đã đánh dấu Accepted nhưng kiểm tra e2e chưa chạy (đã ghi chú)

ADR 0160 và spec giữ trạng thái Accepted, kèm ghi chú rằng kiểm tra end-to-end với SDK (mục 1) còn mở.

## 7. Web e2e: 17 test lỗi có sẵn (nên sửa, không do tính năng này)

`scripts/agent-test.sh web e2e` có 11 test pass và 17 test lỗi, ở các spec `system-navigation` và knowledge. Cùng lỗi tái hiện trên `b518b48a` và trên `main` trước đó, nên không do Inference API. Test mới của Inference API (điều hướng sidebar tới ba trang) đã pass. Việc cần làm: điều tra riêng các test lỗi cũ.

## 8. Các bổ sung không có trong spec (ghi nhận, giữ nguyên)

Các mục này được giữ vì không làm sai invariant. Cần biết khi vận hành hoặc khi review tài liệu:

- Biến môi trường `VOICE_INFERENCE_API_ENABLED` (trong `config/validation.rs`).
- Key `inference_api_enabled` trong `docker/config.prod.example.toml` và `docker/config.test.toml`. Spec chỉ nêu `config.example.toml`.
- `/v1/responses` từ chối `tool_choice` khác `auto`/`none` với `400`. Spec chỉ nêu cho chat.
- `LlmError::UnsupportedCapability` trả `503`. Spec không nêu.
- Ô alias trên trang Tổng quan tự chuyển sang chữ thường.
- Modal tạo key có thêm khối `export INFERENCE_API_KEY=…` và nút copy dự phòng.

## 9. Lệch nhỏ so với spec hoặc ticket (đã cập nhật spec)

Các quyết định dưới đây đã được ghi lại vào `spec.md` và ticket 05: chữ ký async, version catalog, mã lỗi alias, ranh giới 429/503, `tool_choice` của `/v1/responses`.

- Alias trùng API Model Id (`vendor/model`) trả `422 invalid_alias`, không phải `409` như dòng acceptance của ticket 05. Lý do: alias không được chứa `/`, nên trường hợp trùng không thể xảy ra; mã `409` không bao giờ đạt được. Đã duyệt.
- `PUT` alias trên Pool Model chưa lộ ra trả `404 model_not_found`. Ticket 05 ghi `model_not_exposed`. Đã duyệt.
- Range `24h` với `bucket=day` chỉ là một bucket: ngày UTC hiện tại, không phải 24 giờ thực. `range` không hợp lệ trả `422 invalid_range`. `key_id` không tồn tại trả `404 key_not_found`. Spec không nói rõ.
- `authenticate` và `invalidate_keys` là async, không phải sync như spec. Cache key nạp lười ở lần dùng đầu, không nạp khi khởi động.
- Version catalog là hash của toàn bộ row provider và alias. Đảm bảo C5 kể cả khi sửa tag hoặc binding bằng SQL thô, nhưng không phải cơ chế thông báo theo revision.
- `ApiModel` không có field `revision`. Chưa có consumer nào cần.
- `GET /api/admin/inference-api/models` chỉ liệt kê catalog đã lộ ra, nên `enabled` luôn là `true`.
- C1: đã có assert trực tiếp. `c1_dropping_the_stream_returns_the_pool_model_lease` kiểm `active_leases` về 0 sau khi drop stream.

## 10. Chưa xác minh với gateway thật (ghi nhận)

- Gateway ledger gắn nhãn nguồn `inference_api` trong `llm_usage_hourly` chưa được kiểm chứng với gateway thật. Test dùng fake provider nên bỏ qua ledger của gateway.
- Fixture test dùng vendor `anthropic` vì repo không có vendor `openai`. Không ảnh hưởng hành vi nhưng nên biết khi đọc test.

## 11. Trùng lặp code giữa hai translator (đã sửa)

Đã đưa `joined_text` (ghép text parts) và `function_tool` (dựng `ToolDefinition`) vào `translate/mod.rs`. `usage_json` giữ riêng vì tên field khác nhau theo wire format. Chưa tách decode khỏi encode.

Mô tả ban đầu:

`decode_tools`, `usage_json` và các hàm đọc field JSON (`text_of`, `message_text`, `text_field`) gần như giống nhau giữa `translate/openai_chat.rs` và `translate/openai_responses.rs`. Hai file dài 672 và 830 dòng, mỗi file gộp decode, ánh xạ generation và encoder. Cân nhắc đưa helper chung vào `translate/mod.rs` và tách decode khỏi encode. Đây là refactor thuần, không đổi hành vi.

## 12. Test chạy chậm có thể flaky khi tải cao (ghi nhận)

Các test sau đã từng fail dưới tải nhưng pass khi chạy riêng:

- `services::muse_task` (deadline).
- `resilience::idle_drain_waits_for_unfinished_work_instead_of_quarantining`.
- `change_password_wrong_current_is_throttled_after_five_failures`.

Không liên quan trực tiếp đến Inference API. Nếu lặp lại trong CI, cần tách hoặc tăng ngưỡng thời gian.
