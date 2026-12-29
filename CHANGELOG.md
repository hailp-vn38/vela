# Changelog

Định dạng theo [Keep a Changelog](https://keepachangelog.com/vi/1.1.0/); dự án dùng [Semantic Versioning](https://semver.org/lang/vi/). Các bản phát hành được gắn tag git `vX.Y.Z`.

## [Chưa phát hành]

## [0.5.1] - 2026-12-29

### Sửa
- Cài bằng `install.sh`: lưu API key hay mật khẩu trên Admin Web không còn báo thiếu khóa mã hóa. **Bản đã cài phải tự thêm** `[deployment].credential_keys_file` vào `docker/config.prod.toml`; xem [Triển khai](docs/operations/deployment.md#1-cài-bằng-một-lệnh).
- `install.sh`: chạy lại với `--port` khác thì đổi luôn cổng trong `public_ws_url`, và nhắc đổi mật khẩu mặc định sau khi cài.
- `install.sh` và tài liệu không còn nói lần đầu phải chờ tải 2,6 GB model: server chạy ngay, model tải sau trên trang Models. Tài liệu cài đặt, vận hành và schema database được cập nhật theo code.

## [0.5.0] - 2026-12-29

### Thêm
- Cập nhật firmware từ Admin Web: tải bản build lên trang **Firmware**, chọn bản cho từng thiết bị, theo dõi kết quả. Thiết bị tự tải và quay về bản cũ nếu bản mới hỏng. Bo ESP32 còn nạp được qua USB ngay trên trình duyệt. Chưa thử trên bo thật. Xem [thiết kế](docs/firmware-update-design.md) và [ADR 0177](docs/adr/0177-device-firmware-updates.md).
- Server tự sao lưu ba database cùng cài đặt agent mỗi ngày vào `data/backups/<ngày>/` và giữ 7 ngày; lệnh `vela-server restore-database <thư mục hoặc file>` khôi phục toàn bộ khi server dừng.
- Firmware cho Luckfox Pico 86 Panel 1408: trợ lý trên panel cảm ứng, gọi bằng "Alexa" hoặc chạm để nói; nhạc YouTube Music kèm lời bài hát, thời tiết, tin tức, lịch âm, hẹn giờ, lời nhắc, báo thức, việc cần làm; ba cảnh nền; tiếng Việt và tiếng Anh; trang web để điều khiển từ điện thoại; tự cập nhật. Mới chạy trên bản giả lập, chưa kiểm trên bo thật. Xem [hướng dẫn sử dụng](firmware/luckfox-86-panel/docs/huong-dan-su-dung.md).
- Wiki: nguồn vừa nạp được agent `wiki_reviewer` đối chiếu với bản gốc và tự sửa một lần trước khi tổng hợp. Xem [ADR 0178](docs/adr/0178-review-ingested-wiki-sources.md).
- TTS: provider `bambu_onnx` cho giọng Bambu Breeze.
- Admin Web: **Inference API → API** liệt kê mọi endpoint `/v1` kèm tham số, ví dụ curl/Python/Node, response mẫu và bảng lỗi.
- Inference API: `POST /v1/audio/speech` đọc văn bản bằng TTS provider của server và gửi audio dần (`wav`, `pcm`; chưa có `mp3`). `/v1/models` liệt kê thêm `tts/<key>` và `tts`; Usage có số ký tự đã đọc. Xem [Inference API](docs/api/inference-api.md) và [ADR 0174](docs/adr/0174-inference-api-speech.md).
- Admin Web: nút **Khởi động lại server** ở Hệ thống → Cài đặt hệ thống, không cần vào máy chủ. Server tắt êm rồi tự chạy lại.
- Tin tức: tải sẵn nội dung bài sau mỗi lượt thu thập, gắn nhãn bài nào đọc được, bài ngoại ngữ có tóm tắt AI đầy đủ ý; mở bài hiện bản gốc ngay trong lúc dịch. Xem [ADR 0175](docs/adr/0175-news-content-fetched-ahead.md).
- Tin tức: Settings chọn được mốc xoá bài cũ từ 1 đến 7 ngày (`retention_days`, mặc định vẫn 90 ngày). Lưu mốc mới là xoá ngay; bài đã xoá không bị RSS thêm lại.
- Admin Web: Gateway Model có health ngay từ trạng thái lease (không cần traffic trước); dropdown provider hiện model đang chọn bị tắt hoặc thiếu tag kèm lý do và link sửa; tạo model ngoài preset phải xác nhận tags trước khi lưu.
- Inference API: cảnh báo lúc khởi động khi bật `/v1` mà `llm_concurrency < 3`.

### Thay đổi
- **Không nâng cấp được database từ v0.4.0 trở về trước:** toàn bộ migration cũ đã gộp thành một schema gốc, nên server báo `database_schema_incompatible` và không khởi động với database cũ. Import backup từ bản cũ cũng không được hỗ trợ. Hãy cài mới vào thư mục khác, hoặc ghim `--version v0.4.0`.
- **Cần sửa config:** provider, model và mặc định của server chỉ quản lý trên Admin Web. Còn `[providers]` hoặc `[provider_defaults]` trong file thì server không khởi động. Xem [ADR 0171](docs/adr/0171-web-managed-models-and-providers.md).
- Gỡ Muse: tool `muse_task`, sub-agent `cloud_worker` và provider Muse. Xem [ADR 0170](docs/adr/0170-remove-muse.md).
- Admin Web: trang Tổng quan được dựng lại: mở đầu bằng tình trạng hiện tại và việc cần xử lý, sơ đồ đường đi của giọng nói qua VAD, ASR, LLM, TTS, agent kèm trạng thái thiết bị, mức dùng model 7 ngày. Khối tài nguyên máy chủ hiện lại (bản trước bị ẩn).
- Số luồng ONNX (`runtime.onnx.threads.*`) không ghi trong config được tự giảm lúc khởi động, tối đa bằng nửa số nhân CPU. Máy từ 8 nhân trở lên không đổi.
- **Cần sửa config:** các cài đặt vận hành chuyển từ file sang Hệ thống → Cài đặt hệ thống trên Admin web; còn khóa cũ trong file thì server không khởi động và nêu tên từng khóa. Giá trị cũ không tự chuyển, hãy ghi lại trước khi xóa rồi nhập trên web. Gồm: `[device_push]`, `[browser.crawl]`, `[browser.site_auth]`, `[browser.news]`, `[llm]`, `mcp.result_delivery`, `mcp.tool_policy`, ngưỡng và độ dài mẫu giọng trong `[speaker_recognition]`, `enabled`/`transport`/`code_ttl_seconds` của enrollment, `enabled`/`retention_days` của `[database.history]`, `api.inference_api_enabled`, và `enabled` của `[vision]`, `[system_mcp]`, `[memory]`, `[wiki]`, `[orchestrator]`. `VOICE_INFERENCE_API_ENABLED` hết tác dụng. Xem [ADR 0173](docs/adr/0173-system-settings-on-the-admin-web.md).
- Agent nền: chỉ còn một công tắc bật/tắt ở Hệ thống → Cài đặt hệ thống, có hiệu lực sau khi restart. Bỏ trang `/jobs/settings/runtime` và trường `enabled` của `/api/admin/background/settings`. Giá trị `enabled` cũ trong `agent_settings.json` bị bỏ qua, nên server từng tạm dừng ở trang này sẽ nhận Job trở lại; muốn dừng thì tắt Agent nền.
- Config: `config.example.toml` liệt kê mọi khóa đặt được trong file, kèm giải thích và mặc định; test báo lỗi khi thiếu khóa hoặc sai mặc định.
- **Cần sửa config:** bỏ các khóa không còn tác dụng; còn khóa này thì server không khởi động: `limits.vision_concurrency`, `provider_runtime.startup_timeout_ms`, `deployment.profile`, `audio.input_sample_rate`, `output_sample_rate`, `channels`, `frame_ms`, và trong `speaker_recognition`: `max_voiceprint_spaces_per_speaker`, `calibration_source`, `enrollment.min_samples`, `max_samples`, `ttl_ms`.
- Config: Provider Runtime Manager luôn bật, `[provider_runtime]` chỉ để ghi đè giới hạn. Không có mục này thì trước đây mọi provider được nạp lúc khởi động, nay nạp theo nhu cầu.
- Config: mặc định đổi theo giá trị mẫu: `limits.session_event_queue` 64, `limits.urgent_control_queue` 8, enrollment người nói `min_clip_ms` 2000 và `min_speech_ms` 1800.
- **Cần sửa config:** bỏ `endpoint`, `api_key`, `model` khỏi `[orchestrator]`; còn khóa này thì server không khởi động. Agent nền chưa chọn LLM trên web dùng LLM mặc định của server và đổi theo ngay, không cần restart. Xem [ADR 0172](docs/adr/0172-background-agents-use-server-default-llm.md).
- LLM Gateway: stream đóng trước khi upstream báo xong là lỗi với mọi caller. Voice không lưu câu cụt; `/v1` trả frame lỗi trong stream, hoặc `502 upstream_error` trước byte đầu tiên và với request không stream.
- Voice: Gateway Model có trần `first_byte`/`idle` 30 s và tổng 60 s; log `llm_stream_failed` ghi lý do cụ thể và `phase`.
- Inference API: `/v1` dùng một chỗ `Background` của `LlmRuntime` (`429 rate_limited` khi hết chỗ, `503 model_unavailable` khi `llm_concurrency = 1`) và dừng stream khi vượt Request Limits của row. Account cần đăng nhập lại trả `503 model_unavailable`; pool cooldown trả `429` kèm `Retry-After`. Xem [Inference API](docs/api/inference-api.md).
- Agent route: `max_output_tokens` bị giới hạn theo `max_tokens`/`context_limit_tokens` của Gateway Model, như Voice và `/v1`.
- `llm-gateway`: interface public chỉ còn phần chat và vision; bỏ nhóm hàm ghim account không có caller (ADR 0156).
- TTS `chillaudio_ws`: không cần token nữa (ChillAudio không kiểm tra token). Provider không có token không còn báo `provider_runtime_unavailable`; form tạo/sửa provider bỏ ô token cho adapter này.

### Sửa
- Bảo mật: nâng các thư viện có lỗ hổng đã công bố (SQLite, TLS, zip, RSA, MQTT) và thay thư viện thời gian đã ngừng bảo trì.
- Lịch lặp ở múi giờ có giờ mùa hè: việc hẹn vào giờ bị bỏ khi đổi giờ chạy ngay sau đó thay vì mất hẳn hôm ấy. Việt Nam không bị ảnh hưởng.
- LLM: câu trả lời không qua giọng nói (tóm tắt, dịch) bị cắt giữa chừng giờ là lỗi, không còn được lưu như câu hoàn chỉnh; nhiều request cùng gặp token hỏng không còn lần lượt chờ refresh lại.
- Wiki: hai lần lưu nguồn cùng lúc không còn ghi đè nhau; lưu một nguồn đã bị xóa thì báo lỗi thay vì tạo lại.
- Agent nền: Job đã kết thúc quá 90 ngày được tự xóa cùng lịch sử và file kết quả (luôn giữ 10 Job gần nhất của mỗi nguồn); mức dự trữ ổ đĩa `disk_reserve_bytes` giờ kiểm tra dung lượng trống thật.
- Docker: log của mỗi container giới hạn 5 file × 20 MB.
- Tin tức: tiêu đề bài không còn bị thay bằng tên ảnh (`<media:title>`); một lượt dịch lỗi không chặn các bài còn lại, tin mới được dịch trước, và nhận cả câu trả lời JSON nằm trong khối mã Markdown.
- Tắt server: agent nền được dừng ngay khi bắt đầu tắt và nằm trong thời gian chờ chung, nên Job đang chạy được lưu lại để chạy tiếp thay vì bị cắt ngang.
- Import backup báo rõ những dữ liệu nó không mang theo.
- Hội thoại trả lời sớm hơn: câu đầu được tổng hợp giọng ngay khi LLM còn đang viết (kể cả khi Agent có tool), bắt đầu phát khi câu đầu xong, và kết nối tới LLM được dùng lại giữa các lượt. Model rảnh ở lại RAM 2 giờ thay vì 10 phút (`provider_runtime.idle_ttl_ms`), vẫn bị gỡ sớm hơn khi thiếu RAM.
- Thiết bị phát âm báo ngắn khi ASR, LLM hoặc TTS lỗi, thay vì im lặng.
- Dấu chấm bên trong "TP.HCM", "v.v." không còn cắt câu đọc.
- LLM kiểu OpenAI: lỗi 401, 429, 5xx được phân loại đúng; kết nối đứt giữa câu là lỗi, không còn được coi là câu trả lời hoàn chỉnh.
- Số liệu hệ thống có thêm thời gian từ lúc người dùng nói xong tới: có văn bản ASR, có chữ đầu của LLM, có gói âm thanh đầu, và bắt đầu phát.
- Agent nền: tool đọc web không tải được địa chỉ nội bộ và không giữ trang cũ quá 10 phút; tên file do model đặt không còn ghi được ra ngoài thư mục (file chỉ nằm trong kho artifact của Task, không còn bản sao trong thư mục báo cáo); hủy Job là dừng luôn các tool chưa chạy.
- Wiki: sửa và lưu trang trên Admin Web hoạt động trở lại (trước đây luôn báo lỗi 400). Hai người cùng sửa một trang thì người lưu sau được hỏi thay vì ghi đè; tạo trang hoặc nguồn trùng tên không còn xoá nội dung cũ.
- Docker: web proxy chuyển `/v1` (Inference API) tới server; trước đây client nhận trang HTML.
- LLM Gateway: mất mạng đúng lúc token hết hạn không còn bắt đăng nhập lại; token mới không bị mất khi cuộc gọi bị ngắt giữa chừng.
- Voice: ở chế độ Auto/Realtime, một câu nói liền quá giới hạn (mặc định 30 giây, ví dụ tiếng TV) được cắt để nhận dạng rồi nghe tiếp. Trước đây câu đó làm hỏng ASR của mọi thiết bị cho tới khi khởi động lại server.
- Voice: ASR hoặc VAD dọn dẹp chậm được dùng lại sau khi xong việc, không còn mất chỗ tới khi khởi động lại; ASR/VAD rảnh được gỡ khỏi RAM đúng lúc. Provider `chillaudio_task` nạp được cả khi dịch vụ từ xa đang tắt.
- Voice: hai thiết bị nói cùng lúc không còn giành worker TTS của nhau giữa hai câu.
- Nhắc nhở thiết bị: thiết bị không báo đã phát xong một nhắc nhở thì các nhắc nhở sau vẫn được phát, không cần kết nối lại.
- **Cần xem lại lịch:** cron dùng số thứ trong tuần của Unix (0 hoặc 7 là Chủ nhật, 1 là thứ Hai) cho lịch của agent và crawl. Trước đây `1` là Chủ nhật và `0` bị từ chối, nên lịch dạng số đã lưu sẽ đổi ngày chạy. Lịch của agent đã tính sẵn lượt kế tiếp vẫn chạy lượt đó theo ngày cũ.
- Nhắc nhở thiết bị: dời giờ một nhắc nhở đã quá hạn thì có thông báo mới ở giờ mới; xóa thông báo của nhắc nhở còn chờ không còn làm bộ hẹn giờ quét database liên tục.
- Thông báo tác vụ và nhắc nhở của agent không còn ngừng hẳn sau khi server xử lý sự kiện không kịp.
- Web Crawl: bật lại flow từng chạy thì chờ giờ kế tiếp thay vì chạy ngay.
- Inference API: tắt hoặc thu hồi API key ngay sau khi key vừa được dùng không còn lỗi (`409 revision_conflict` khi tắt).
- Provider Runtime Manager: provider local bị lỗi (unhealthy/quarantined) mà không còn phiên nào dùng được gỡ và nạp lại ngay ở lần dùng kế tiếp, thay vì bị từ chối tới hết `idle_ttl_ms` (mặc định 10 phút) ([ADR 0071](docs/adr/0071-versioned-provider-runtime-manager.md)).
- Provider Runtime Manager: gỡ một model chậm không còn chặn các provider khác nạp hoặc trả runtime.
- Provider Runtime Manager: khi thiếu RAM thật, nạp model mới sẽ gỡ model local đang rảnh thay vì từ chối ngay ([ADR 0165](docs/adr/0165-adaptive-provider-runtime-memory-admission.md)).
- Provider Runtime Manager: ước lượng RAM đo bằng physical footprint trên macOS và không thấp hơn 1/4 giá trị mặc định; chỉnh mặc định theo số đo cho `kokoro_vi_onnx`, `zerotts_onnx`, `vieneu` (1,5 GiB mỗi worker) và `sensevoice_sherpa_offline` (768 MiB mỗi worker).

## [0.4.0] - 2026-12-09

### Thêm
- Tin tức: crate `news` thu thập RSS theo lịch (`news.sqlite` riêng), dịch tiêu đề qua LLM, xem chi tiết bài dạng Markdown qua browser role `News` (cache 7 ngày). REST `/api/admin/news/*` và page Tin tức trong admin web (danh sách, chi tiết, nguồn, chủ đề, settings, nút Làm mới ngay). Xem [Flow 18](docs/flows/18-news.md).
- Tin tức: Settings chọn được LLM dùng để dịch trong các LLM chat ở config và database (`llm_provider`, mặc định là LLM mặc định của server).

## [0.2.4] - 2026-12-08

### Sửa
- Orchestrator: lệnh hủy không còn bị mất khi run vừa chuyển sang trạng thái chờ (`waiting_retry`/`waiting_user`).
- Kokoro VI: chạy G2P trong tiến trình bằng `sea-g2p-rs`.
- Docker: cache dependency của server bằng cargo-chef.
- CI: bỏ các điều kiện phụ thuộc thời gian khiến test chập chờn (watcher, shutdown, hủy parent/child), format lại code.

## [0.2.3] - 2026-12-07

### Sửa
- Release: image ghcr.io gắn nhãn nguồn nên hiện trong mục Packages của repo.

## [0.2.2] - 2026-12-07

### Thêm
- Trình cài đặt Docker một dòng (`install.sh`) đính kèm GitHub Release; image `vela-server` và `vela-web` đa kiến trúc (amd64, arm64) trên GitHub Packages (ghcr.io).

### Sửa
- Release: image server build được trong Docker (đưa `benchmarks/performance_tester/workloads` vào build context), sửa tải ONNX Runtime, bỏ các job build native lỗi, sửa các workflow CI.
- Server: chỉ mở wiki vault khi có thành phần cần dùng.

## [0.2.0] - 2026-12-07

### Thêm
- Crate `orchestrator` (agent và Task runtime: engine, subagent, compaction, schedules, recipe, artifact) và crate `wiki` (vault, index, tìm kiếm, sync, đồ thị, bộ công cụ wiki, binary `wiki-mcp`); server chạy trực tiếp trên hai crate này.
- Auto-flow loop: một Task `wiki_ingestor` cho mỗi nguồn.
- Công cụ video (`video_create`, `video_concat`), web/HTML và báo cáo markdown nay thuộc `vela-server`; prompt agent mặc định chuyển sang `crates/vela-server/prompts`.
- Adapter TTS và ASR ChillAudio cho Task.
- Crate `web-crawl` (frontier, robots, politeness, scope, phát hiện thay đổi) và builtin crawl flow `rust-lang-home` ([ADR 0162](docs/adr/0162-web-crawl-engine-boundary.md)).
- Module browser CDP với các role `crawl`, `site_auth`, `trusted`; chạy trình duyệt Obscura trong Docker Compose.
- Inference API ([ADR 0160](docs/adr/0160-inference-api.md)), Device Push Channel qua MQTT ([ADR 0153](docs/adr/0153-device-push-static-broker-credentials.md)), `direct_speech` từ client ([ADR 0161](docs/adr/0161-client-direct-speech-message.md)).
- Provider Runtime Manager tự lấy ngân sách bộ nhớ từ RAM của OS, từ chối admission khi RAM thật không đủ, đo RSS khi build để học estimate theo dấu vân tay (bảng `provider_runtime_memory_estimates`), và evict runtime idle khi RAM thấp. Bảng `[provider_runtime.estimated_peak_bytes]` giờ là tùy chọn ([ADR 0165](docs/adr/0165-adaptive-provider-runtime-memory-admission.md)).
- Tài liệu nền tảng: mục lục, getting started, kiến trúc, tham chiếu cấu hình, đặc tả WebSocket V1, `LICENSE`, `SECURITY.md`, `CONTRIBUTING.md`.

### Sửa
- Browser: gửi session cookie không có `expires`; tương thích các điểm lạ của CDP trong Obscura.
- Web crawl: siết chặt sau review.
