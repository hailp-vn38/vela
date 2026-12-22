# Providers

Provider là adapter thực thi một năng lực: **VAD, ASR, LLM, TTS** (và `speaker` cho Template binding). Hướng dẫn này nói cách chọn, khai báo, gắn và kiểm tra provider. Chi tiết contract: [provider-config-bindings](../api/provider-config-bindings.md), [live-testing](../api/live-testing.md).

## 1. Danh mục adapter

| Loại | `adapter` | Chạy ở đâu | Ghi chú |
| --- | --- | --- | --- |
| VAD | `silero_onnx` | local ONNX | Ngưỡng `speech_threshold`, `end_silence_ms`... |
| ASR | `zipformer_sherpa` | local | Streaming |
| ASR | `gipformer_sherpa_offline` | local | Offline: đệm PCM, giải mã một lần ở cuối câu |
| ASR | `sensevoice_sherpa_offline` | local | Đa ngôn ngữ (auto, en, zh, ja, ko, yue), INT8 |
| ASR | `chillaudio_task_asr` | remote | 10 ngôn ngữ (`language`, mặc định `vi-VN`); đệm PCM, upload một lần ở cuối câu; không cần token |
| LLM | `openai` | remote | Tương thích OpenAI, dùng API key trực tiếp |
| LLM | `opencode_free` | remote | Xem [opencode-free](../providers/opencode-free.md) |
| LLM | `gateway:<model ref>` | nội bộ | Model qua tài khoản OAuth của LLM Gateway ([llm-gateway](llm-gateway.md)); không có dòng `providers` |
| TTS | `zerotts_onnx` | local | `delivery_mode`, `preload` |
| TTS | `vieneu` | local CPU | Model Preparation tải asset |
| TTS | `kokoro_vi_onnx` | local | Model Preparation tải voicepack và từ điển SEA-G2P |
| TTS | `kokoro_vi_lite_onnx` | local | 9 MB, không sidecar |
| TTS | `vifasttts_onnx` | local | Pure-Rust CPU |
| TTS | `bambu_onnx` | local | Bambu Breeze (StyleTTS 2, fine-tune Kokoro), 10 giọng Bắc/Nam, 325 MB, không sidecar |
| TTS | `chillaudio_ws` | remote | Cần `[runtime.chillaudio].ws_url`; không cần token; không qua Model Preparation |
| TTS | `chillaudio_task_tts` | remote | 127 giọng, 10 ngôn ngữ qua HTTP task API; không cần token |
| TTS | `edge_tts` | remote | Giọng Microsoft Edge Read Aloud (142 locale) |
| Speaker | `campplus_sherpa` | local | Tích hợp sẵn, không bind qua Template ([speaker-recognition](speaker-recognition.md)) |

Registry được biên dịch sẵn vào binary ([ADR 0043](../adr/0043-compile-time-provider-registry.md)): thêm adapter mới cần build lại. Xem danh mục và khả năng thực tế qua `GET /api/admin/provider-adapters`.

## 2. Provider nằm trong DB

Provider được tạo và sửa trên Studio (hoặc `POST /providers`), lưu trong DB và áp dụng không cần restart. File config không khai báo provider ([ADR 0171](../adr/0171-web-managed-models-and-providers.md)).

- Credential của provider được mã hóa; cần khóa credential trước ([deployment](../operations/deployment.md), [security](../operations/security-hardening.md)). Credential và endpoint không bao giờ được trả về.
- Model Gateway hiện trong danh sách provider LLM với khóa `gateway:<model>`, chỉ đọc ở đây và được sửa trên trang LLM Gateway.

## 3. Cách chọn provider cho một cuộc hội thoại

Thứ tự ưu tiên khi admit một phiên:

1. **Template binding**: `PUT /templates/{key}/providers/{kind}` với `{"provider_key": "…"}` và header `If-Match: "<revision>"`.
2. Slot chưa bind: dùng **provider mặc định của server**, chọn ở mục *Server default providers* trên trang Providers (`PUT /provider-defaults/{type}`).
3. Slot speaker chưa bind: không có speaker.

Binding tới provider đã biến mất thì phiên mới bị **từ chối** (fail closed); chỉ slot chưa bind mới thừa hưởng mặc định. Device có thể ghi đè Template riêng; Agent có Template mặc định. Không tắt hoặc xóa được provider đang là mặc định.

## 4. Thêm provider mới

Studio: Providers → Add → chọn adapter; điền cấu hình và credential; dùng **Test** trước khi lưu ("draft" test chạy trên bản nháp chưa lưu). Adapter local chỉ chọn được khi gói model của nó đã được tải trên trang Models. Tham số từng adapter: [configuration.md](../reference/configuration.md#provider-và-provider-mặc-định).

TTS local: `[workers.tts].max_workers ≥ 2` mới bật Background TTS.

## 5. Model assets

Mỗi provider local sở hữu asset của nó ([ADR 0076](../adr/0076-provider-owned-model-assets.md)):

- Gói model của mỗi adapter local được tải trên trang Models của Admin web, kèm tiến độ; server không tải model lúc start ([ADR 0171](../adr/0171-web-managed-models-and-providers.md)).
- Provider remote không tải gì.
- Thiếu file model thì provider đó không nạp được cho tới khi tải lại; server vẫn start.
- `POST /providers/{key}/prepare` nạp runtime chủ động.

## 6. Kiểm thử

| Việc | Endpoint |
| --- | --- |
| Test provider đã lưu | `POST /providers/{key}/test/{llm,tts,asr,vad}` |
| Test bản nháp | `POST /provider-tests/{llm,tts,asr}` (cần Provider Runtime Manager và ước lượng bộ nhớ của adapter) |
| Khả năng | `GET /providers/{key}/capabilities`; `POST /provider-adapters/{adapter}/capabilities/discover` |
| Sức khỏe | `GET /providers/health`, `POST /providers/{key}/health/check` |
| Lượng dùng LLM | `GET /providers/{key}/usage?range=24h|7d|30d&bucket=hour|day`, `GET /llm-usage` |

Kết quả test không tự thay đổi binding hay duyệt tool. Các nguyên tắc chung: không retry ngầm của provider ([ADR 0023](../adr/0023-zero-provider-retries.md)), timeout và hủy theo contract từng loại. Health probe chỉ chạy cho provider đang bind hoặc có traffic gần đây (`[provider_health]`).

## 7. Provider Runtime Manager

Bộ quản lý runtime có giới hạn (`[provider_runtime]`, tùy chọn) nạp provider theo nhu cầu với giới hạn bộ nhớ, hàng chờ và TTL nhàn rỗi; cần đo từng adapter trên máy thật trước khi bật ([configuration.md](../reference/configuration.md#provider_runtime-tùy-chọn)). Có nó, test provider cold/unbound và binding config instance mới hoạt động. Phiên giữ phiên bản provider chính xác từ lúc admit đến hết phiên, nên đổi cấu hình chỉ áp dụng cho phiên mới.

## 8. Giới hạn chạy đồng thời

`[limits]`: `llm_concurrency`, `tts_concurrency`, `voice_admission_wait_ms` (chờ capacity trước khi từ chối). `[workers.*]`: số worker VAD/ASR/TTS và hàng đợi. Quá capacity thì từ chối thay vì xếp hàng vô hạn.

## 9. Benchmark

`provider-bench` và `provider-runtime-bench` đo provider thật (có thể tải model và gọi dịch vụ thật). Xem mục "Provider benchmarks" trong [README](../../README.md) và [ADR 0159](../adr/0159-single-provider-benchmark-module.md).

## 10. Thêm adapter mới (nhà phát triển)

1. Cài đặt trait của loại tương ứng (`providers/<kind>/traits.rs`) trong thư mục adapter.
2. Thêm một `ProviderAdapterRegistration` vào `REGISTRATIONS` (`providers/registry.rs`, [ADR 0147](../adr/0147-single-provider-adapter-registration.md)) và khai báo descriptor, khả năng, ước lượng bộ nhớ.
3. Thêm qualification/test cho adapter ([ADR 0068](../adr/0068-compile-time-qualification-providers.md)); chạy `scripts/agent-test.sh targeted <tên>`.
4. Cập nhật tài liệu cấu hình và `config.example.toml`.

Từng bước chi tiết: [development/extending.md](../development/extending.md#1-thêm-provider-adapter). Xem thêm [architecture.md](../architecture.md#7-mở-rộng).
