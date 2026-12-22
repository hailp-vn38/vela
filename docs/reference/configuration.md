# Tham chiếu cấu hình

Nguồn: [`config.example.toml`](../../config.example.toml) và `crates/vela-server/src/config/`. Cột "Mẫu" là giá trị trong file mẫu, không nhất thiết là mặc định trong mã khi khóa bị bỏ. Khóa không được nhận dạng hoặc đã bị gỡ (ví dụ `database.enabled`, `database.devices.admission_enabled`) làm startup thất bại.

Đường dẫn file cấu hình: biến môi trường `VELA_CONFIG`, mặc định `config.toml` ở thư mục chạy. Tên biến `VELA_*` cũ còn được đọc dưới dạng `VOICE_AGENT_*`.

## Biến môi trường

| Biến | Ghi đè |
| --- | --- |
| `VELA_CONFIG` | Đường dẫn file TOML |
| `VOICE_SERVER_BIND` | `server.bind` |
| `VOICE_PUBLIC_WS_URL` | `server.public_ws_url` |
| `VOICE_AUTH_TOKEN` | `auth.token` |
| `VOICE_DATABASE_URL` | `database.url` |
| `VOICE_ADMIN_ENABLED` | `api.enabled` (`true`/`false`) |
| `VOICE_ADMIN_JWT_SECRET` | `api.jwt_secret` |
| `VOICE_INFERENCE_API_ENABLED` | `api.inference_api_enabled` |
| `VOICE_ONNX_RUNTIME_LIB` | `runtime.onnx.library` |
| `VOICE_SYSTEM_MCP_JWT_KEY` | Khóa JWT của System MCP (phải khác `api.jwt_secret`) |
| `VOICE_WIKI_MCP_ENABLED`, `VOICE_WIKI_MCP_TOKEN`, `VOICE_WIKI_MCP_READ_TOKEN`, `VOICE_WIKI_MCP_WRITE_TOKEN` | `wiki.mcp.*` |
| `VOICE_DEVICE_PUSH_BROKER_PASSWORD`, `VOICE_DEVICE_PUSH_CLIENT_PASSWORD` | `device_push.broker_password`, `device_push.client_password` |
| `VOICE_ADMISSION_WAIT_MS` | `limits.voice_admission_wait_ms` |
| `VOICE_CREDENTIAL_KEY_VERSION`, `VOICE_CREDENTIAL_KEY_<n>` | Khóa mã hóa credential (xem `[deployment]`) |
| `VOICE_NOTIFICATION_ZALO_BOT_TOKEN` | Token kênh thông báo Zalo |
| `VOICE_MCP_<TÊN>_TOKEN` | Token của External MCP server theo tên |

`VOICE_DEVICE_PUSH_SECRET` không còn dùng; đặt riêng broker và client password. Biến chỉ liệt kê tên đọc được trong mã; kiểm tra `config/validation.rs` khi cần chi tiết.

## `[server]`

| Khóa | Mẫu | Ý nghĩa |
| --- | --- | --- |
| `bind` | `127.0.0.1:8000` | Địa chỉ lắng nghe HTTP/WS |
| `public_ws_url` | `ws://127.0.0.1:8000/voice/v1/` | URL WS gửi cho Device qua OTA |
| `hello_timeout_ms` | `5000` | Thời gian chờ `hello` sau upgrade |

## `[auth]`

| Khóa | Mẫu | Ý nghĩa |
| --- | --- | --- |
| `token` | `""` | Bearer token cho voice. Rỗng tắt bearer nhưng Device vẫn phải qua admission. Độc lập với `api.jwt_secret` |

## `[database]`

| Khóa | Mẫu | Ý nghĩa |
| --- | --- | --- |
| `url` | `sqlite://data/server/vela.db` | SQLite bắt buộc. Một process sở hữu một đường dẫn local. SQLite không hỗ trợ NFS/SMB hoặc nhiều process cùng ghi |
| `max_connections` | `5` | Kích thước pool |
| `busy_timeout_ms` | `5000` | Chờ khóa SQLite |
| `migrate_on_start` | `true` | Chạy migration khi khởi động (forward-only) |

News tạo `news/news.sqlite` trong thư mục chứa database server. Nếu database server nằm trong thư mục `server/`, thư mục `news/` nằm cùng cấp với `server/`.

### `[database.devices]`

| Khóa | Mẫu | Ý nghĩa |
| --- | --- | --- |
| `auto_register` | `false` | Tự đăng ký Device lạ. Không bật cùng enrollment |

### `[database.devices.enrollment]`

| Khóa | Mẫu | Ý nghĩa |
| --- | --- | --- |
| `enabled` | `false` | Bật enrollment bằng mã sáu chữ số |
| `code_ttl_seconds` | `600` | Hạn của mã |
| `retention_seconds` | `86400` | Giữ bản ghi enrollment |
| `cleanup_interval_seconds` | `60` | Chu kỳ dọn |
| `max_pending` | `1000` | Số enrollment chờ tối đa |
| `transport` | `websocket` | `websocket` (có audio hướng dẫn) hoặc `ota` (activation/polling) |
| `ws_max_connections` | `32` | Số Enrollment Session đồng thời |
| `ws_timeout_seconds` | `120` | Hạn tuyệt đối mỗi Enrollment Session |
| `ws_poll_interval_ms` | `2000` | Chu kỳ kiểm tra claim |
| `ws_prompt_repeat_seconds` | `60` | Lặp lại lời nhắc đọc mã |
| `prompt_assets_dir` | `assets/enrollment/vi-VN` | Thư mục 11 WAV; thiếu hoặc sai làm startup thất bại. Có sẵn trong repo; xem `assets/enrollment/README.md` |

### `[database.history]`

Transcript lưu trữ. Mặc định tắt: không có writer, queue hay task nào chạy, nhưng retention, đọc Admin API và purge vẫn hoạt động.

| Khóa | Mẫu | Ý nghĩa |
| --- | --- | --- |
| `enabled` | `false` | Bật ghi transcript |
| `retention_days` | `30` | Thời gian giữ; thuộc về archive, không phụ thuộc `enabled` |
| `queue_capacity` | `256` | Số bản ghi writer giữ trước khi bỏ. Bỏ một bản ghi chỉ mất dòng đó, không ảnh hưởng lượt hay kết nối |

## `[api]`

| Khóa | Mẫu | Ý nghĩa |
| --- | --- | --- |
| `enabled` | `false` | Mount Admin API `/api/admin/*` và Studio |
| `inference_api_enabled` | `false` | Mount Inference API `/v1` (cần `enabled`) |
| `jwt_secret` | `""` | Khóa ký Admin Web Token, tối thiểu 32 ký tự, không trùng `auth.token` hay khóa JWT của System MCP |

Database mới có Admin Password mặc định `admin`, bắt buộc đổi ở lần đăng nhập đầu.

## `[orchestrator]`

Runtime tác vụ nền (Jobs). Agent nền dùng LLM chọn trên web (Jobs → Settings); chưa chọn thì dùng LLM mặc định của server ([ADR 0172](../adr/0172-background-agents-use-server-default-llm.md)). Còn khóa cũ `endpoint`, `api_key` hoặc `model` thì server báo lỗi và không khởi động. Đặt `enabled = false` nếu chỉ chạy voice.

| Khóa | Mẫu | Ý nghĩa |
| --- | --- | --- |
| `enabled` | `true` | Bật Jobs |
| `store_dir`, `reports_dir`, `work_dir`, `prompts_dir` | `data/orchestrator/...` | Thư mục dữ liệu |
| `skills_dir` | `skills` | Thư mục Skills Markdown |
| `default_timezone` | `Asia/Ho_Chi_Minh` | Múi giờ cho lịch |
| `context_limit_tokens` | `128000` | Ngân sách context của runtime; cũng là giá trị dự phòng khi LLM không khai báo |
| `max_output_tokens` | `16000` | Token đầu ra tối đa khi LLM không khai báo |
| `request_timeout_ms` | `120000` | Timeout mỗi request khi LLM không khai báo |
| `max_concurrent_root_runs` | `4` | Số run gốc đồng thời |

## `[device_push]`

Kênh đẩy tới Device qua MQTT ([ADR 0153](../adr/0153-device-push-static-broker-credentials.md)). Tắt mặc định. Khi bật phải đặt đủ sáu trường kết nối.

| Khóa | Ý nghĩa |
| --- | --- |
| `enabled` | Bật (mẫu `false`) |
| `endpoint` | `host:port` công khai gửi cho Device (TLS thường `:8883`; LAN tin cậy dùng `:1883`) |
| `broker_url` | `mqtts://...` hoặc `mqtt://host:port` |
| `broker_username`, `broker_password` | Tài khoản server dùng; password qua `VOICE_DEVICE_PUSH_BROKER_PASSWORD` |
| `client_username`, `client_password` | Tài khoản chung gửi cho Device và Web Assistant; password qua `VOICE_DEVICE_PUSH_CLIENT_PASSWORD` |
| `web_endpoint` | Đường dẫn proxy cùng origin hoặc URL `ws://`/`wss://` tuyệt đối (ví dụ `/mqtt-ws`) |
| `keepalive_seconds` | `60` |
| `presence_interval_seconds` | `60`; `0` tắt Presence Beat, nếu khác `0` tối thiểu 15 |

Xem [device-push-mqtt-setup.md](../device-push-mqtt-setup.md).

## `[shutdown]`, `[browser]`, `[provider_health]`

| Mục | Khóa | Mẫu | Ý nghĩa |
| --- | --- | --- | --- |
| `[shutdown]` | `grace_ms` | `15000` | Thời gian drain kết nối khi tắt |
| `[browser]` | `max_sessions` | `4` | Số browser session đồng thời |
| | `acquire_timeout_secs` | `10` | Chờ lấy session |
| `[browser.crawl]`, `[browser.site_auth]` | `kind`, `endpoint` | `connect`, `http://127.0.0.1:9222/9223` | Role browser; chỉ nối tới endpoint CDP do bên ngoài quản lý |
| `[provider_health]` | `enabled` | `true` | Probe miễn phí chỉ khi provider đang bind hoặc có traffic LLM gần đây |
| | `used_interval`, `stale_after`, `usage_window` | `5m`, `15m`, `24h` | |

Section `[browser.trusted]` đã bị gỡ: `config.toml` còn section này phải xóa trước khi nâng cấp, vì server từ chối khởi động.

## `[audio]`, `[websocket]`, `[limits]`

| Mục | Khóa | Mẫu | Ý nghĩa |
| --- | --- | --- | --- |
| `[audio]` | `input_sample_rate` | `16000` | Uplink (cố định theo V1) |
| | `output_sample_rate` | `24000` | Downlink |
| | `channels` | `1` | |
| | `frame_ms` | `60` | |
| | `max_utterance_ms` | `30000` | Độ dài một câu nói tối đa |
| `[websocket]` | `max_frame_bytes` | `65536` | Vượt thì đóng `1009` |
| | `ping_interval_ms` | `0` | Ping từ server; `0` không heartbeat. Nếu đặt phải nhỏ hơn `idle_timeout_ms` |
| | `idle_timeout_ms` | `300000` | Idle Close `1001`; `0` tắt |
| | `write_timeout_ms` | `10000` | Timeout mỗi lần gửi |
| `[limits]` | `session_event_queue` | `64` | Hàng đợi sự kiện phiên |
| | `outbound_control_queue`, `urgent_control_queue`, `outbound_audio_queue` | `32`, `8`, `32` | Ba hàng đợi writer (urgent > control > audio) |
| | `llm_concurrency`, `tts_concurrency` | `2`, `2` | Đồng thời cho voice |
| | `voice_admission_wait_ms` | `1000` | Chờ capacity provider; `0` là fail-fast ([ADR 0155](../adr/0155-bounded-admission-wait-for-voice.md)) |

## Provider và provider mặc định

File config không khai báo provider. Provider, provider mặc định của từng loại (`vad`, `asr`, `llm`, `tts`) và gói model được quản lý trên Admin web và lưu trong DB ([ADR 0171](../adr/0171-web-managed-models-and-providers.md)). File còn mục `[providers]` hoặc `[provider_defaults]` thì server báo lỗi và dừng: xóa hai mục đó, tạo lại provider trên web và chọn mặc định.

Vision dùng runtime LLM đã nạp đầu tiên có tag `vision`.

Công cụ benchmark vẫn đọc `[providers.<kind>.instances.<id>]` và `[provider_defaults]` trong file config riêng của benchmark.

Mỗi provider có `adapter` và tham số riêng (trên web là cấu hình của provider):

| Loại | `adapter` | Tham số chính |
| --- | --- | --- |
| VAD | `silero_onnx` | `min_speech_ms` 180, `end_silence_ms` 600, `pre_roll_ms` 300, `speech_threshold` 0.50, `exit_threshold` 0.35 |
| ASR | `zipformer_sherpa` | `decoding_method` (`greedy_search`) |
| ASR | `gipformer_sherpa_offline` | `decoding_method` (`modified_beam_search`), `max_active_paths` 4. Offline: đệm PCM, giải mã một lần ở cuối câu |
| ASR | `sensevoice_sherpa_offline` | `language` (`auto`, en, zh, ja, ko, yue), `use_itn` |
| ASR | `chillaudio_task_asr` | `language` (`vi-VN` mặc định; en-US, zh-CN, ja-JP, th-TH, id-ID, es-ES, pt-BR, fr-FR, de-DE); remote, không cần token |
| LLM | `openai` | `api_key`, `base_url`, `model` |
| TTS | `zerotts_onnx` | `voice`, `delivery_mode`, `preload` |
| TTS | `chillaudio_ws` | `voice` (cần `[runtime.chillaudio].ws_url`); remote, không cần token, không qua Model Preparation |
| TTS | `chillaudio_task_tts` | `voice` (mặc định `BV421_vivn_streaming`), `language` (tùy chọn, suy ra từ giọng), `preload`; remote, không cần token |
| TTS | `edge_tts` | `voice`, `language`, `speed_percent` (50–200), `pitch_hz` (-50…50), `preload` |
| TTS | `vieneu` | `voice`, `language`, `speed_percent` (Nano: 50–200; Turbo giữ 100), `preload` |
| TTS | `kokoro_vi_onnx` | `voice`, `language`, `speed_percent`, `preload` |
| TTS | `kokoro_vi_lite_onnx` | như trên |
| TTS | `vifasttts_onnx` | `voice`, `language`, `speed_percent`, `preload` |
| TTS | `bambu_onnx` | `voice` (mặc định `vi_nu2_bac`), `language`, `speed_percent`, `preload` |

Tốc độ TTS dùng chung `speed_percent` (100 = tốc độ tự nhiên). `pitch_hz` chỉ có ở `edge_tts`. `zerotts_onnx`, `chillaudio_ws`, `chillaudio_task_tts` và VieNeu Turbo không chỉnh được tốc độ.

Server không tải model lúc start: gói model của adapter local được tải trên trang Models của Admin web, và chỉ tạo được provider local khi gói đã có. Danh sách adapter đầy đủ theo [ADR 0043](../adr/0043-compile-time-provider-registry.md).

## `[vision]`

| Khóa | Mẫu | Ý nghĩa |
| --- | --- | --- |
| `enabled` | `false` | Bật `/mcp/vision/explain` |
| `public_url` | `http://127.0.0.1:8000/mcp/vision/explain` | URL công khai cho client |
| `max_image_bytes` | `5242880` | |
| `max_question_bytes` | `4096` | |
| `advertise_via_mcp` | `false` | |

## `[tts]`, `[speech_output]`

| Khóa | Mẫu | Ý nghĩa |
| --- | --- | --- |
| `tts.timeout_ms` | `15000` | Voice: chờ PCM đầu/kế tiếp. Chẩn đoán: tổng ngân sách |
| `speech_output.min_chars` | `24` | Độ dài tối thiểu để cắt đoạn đọc |
| `speech_output.soft_break_min_chars` | `48` | Ngưỡng cắt mềm |
| `speech_output.max_chars` | `160` | Độ dài tối đa một đoạn |
| `speech_output.pending_segments` | `8` | Số đoạn chờ TTS |

## `[workers.*]`

| Mục | Khóa | Mẫu |
| --- | --- | --- |
| `[workers.vad]` | `max_workers`, `command_queue_capacity`, `reset_timeout_ms`, `cleanup_grace_ms` | `4`, `32`, `15000`, `5000` |
| `[workers.asr]` | `max_workers`, `command_queue_capacity`, `final_timeout_ms`, `cleanup_grace_ms` | `2`, `32`, `15000`, `5000` |
| `[workers.tts]` | `max_workers`, `command_queue_capacity`, `cleanup_grace_ms`, `replicas` | `2`, `32`, `5000`, `logical` |

`workers.tts.max_workers` ≥ 2 mới bật Background TTS. `replicas = "host_budget"` giới hạn theo `cores / runtime.onnx.threads.<adapter>` (tối thiểu 1) để tiết kiệm RAM; việc vượt giới hạn bị từ chối như hết capacity.

## `[speaker_recognition]`

CAM++ là runtime tích hợp, không phải provider/Template binding. Kết quả chỉ để cá nhân hóa, không phải xác thực.

| Khóa | Mẫu |
| --- | --- |
| `similarity_threshold` | `0.5` |
| `max_speakers`, `max_candidates_per_agent` | `256`, `32` |
| `observe.min_clip_ms`, `min_speech_ms`, `max_window_ms`, `join_timeout_ms` | `1000`, `800`, `6000`, `10000` |
| `enrollment.min_clip_ms`, `max_clip_ms`, `min_speech_ms`, `max_window_ms` | `2000`, `10000`, `1800`, `6000` |
| `enrollment.max_open_enrollments`, `max_audio_body_bytes` | `16`, `524288` |

## `[deployment]`

| Khóa | Mẫu | Ý nghĩa |
| --- | --- | --- |
| `credential_keys_file` | (comment) `docker/credential-keys.json` | File JSON `{current_version, keys:{"1":"<base64 32 byte>"}}`, lưu tách khỏi SQLite, ưu tiên hơn biến môi trường. Tạo khóa: `openssl rand -base64 32`. Mất khóa thì credential đã lưu không dùng được |
| `speaker_pilot` | `false` | Chỉ một voice pipeline hoạt động toàn process |
| `profile` | `development-noncommercial` | Profile triển khai |

## `[runtime.*]`

| Khóa | Mẫu | Ý nghĩa |
| --- | --- | --- |
| `runtime.onnx.library` | `runtime/onnxruntime/libonnxruntime.dylib` | Đường dẫn ONNX Runtime (macOS `.dylib`, Linux `.so`) |
| `runtime.onnx.shared_pool_threads` | (tắt) | Một pool intra-op chung cho Silero, Kokoro, VieNeu, ZeroTTS, ViFastTTS; cần restart. Đo trước khi bật |
| `runtime.onnx.threads.<adapter>` | campplus 1, silero 1, zipformer 2, gipformer 4, sensevoice 4, zerotts 2, vieneu 2, kokoro 2/2, vifasttts 2 | Số luồng do server quản lý; Admin không ghi đè được |
| `runtime.chillaudio.ws_url`, `timeout_ms` | `12000` | Endpoint ChillAudio |

## `[provider_runtime]` (tùy chọn)

Provider Runtime Manager có giới hạn. Ngân sách bộ nhớ resident lấy từ OS: 60% giới hạn RAM của host hoặc cgroup, không vượt `max_resident_bytes` nếu có đặt. OS không đọc được thì dùng `max_resident_bytes`, không có thì 8 GiB. Khi RAM khả dụng thật không đủ, admission evict runtime local idle nếu việc đó đủ bù phần thiếu, nếu không thì từ chối; và một task nền evict runtime idle khi RAM thấp ([ADR 0165](../adr/0165-adaptive-provider-runtime-memory-admission.md)).

`max_parallel_loads` 1, `max_pending_loads` 8, `max_waiters` 64, `max_resident_bytes` không đặt (theo OS), `max_resources` 16, `max_version_entries` 128, `admission_timeout_ms` 5000, `startup_timeout_ms` 60000, `failure_cooldown_ms` 1000, `idle_ttl_ms` 600000.

Estimate bộ nhớ của mỗi adapter không cần khai báo: adapter local dùng `default_peak_bytes_per_replica` trong registration nhân với số physical replica, adapter remote dùng 64 MiB. `[provider_runtime.estimated_peak_bytes]` là override tùy chọn theo adapter (ví dụ `campplus_sherpa` 256 MiB, `zerotts_onnx` 3 GiB, `vieneu` 3 GiB) và thắng mọi nguồn khác. Để bỏ một giá trị đã học bị sai, đặt override trong bảng này hoặc xóa dòng tương ứng trong bảng `provider_runtime_memory_estimates` rồi khởi động lại. Provider draft inference trong Studio cần manager.

## `[llm]`, `[llm.tools]`, `[agent]`

| Khóa | Mẫu | Ý nghĩa |
| --- | --- | --- |
| `llm.max_history_messages` | `40` | Số tin nhắn lịch sử tối đa gửi model |
| `llm.max_tool_result_chars` | `12000` | Cắt kết quả tool trước khi đưa lại model |
| `llm.tools.max_calls_per_round` | `8` | Hợp lệ 1–32 |
| `llm.tools.max_rounds_per_turn` | `4` | Hợp lệ 1–8 |
| `llm.tools.execution_budget_ms` | `30000` | Hợp lệ 1–120000 |
| `agent.name`, `language`, `persona` | `Mây`, `vi-VN`, … | Persona mặc định; bỏ `[agent]` để dùng built-in |
| `agent.prompt_template` | (comment) | Đường dẫn template prompt tùy chỉnh |

Các giới hạn `llm.tools` là trần cứng: `0` hoặc ngoài phạm vi làm startup thất bại, và vượt trần thì kết thúc lượt chứ không tạo kết quả tool giả.

## `[mcp]`

| Khóa | Mẫu | Ý nghĩa |
| --- | --- | --- |
| `enabled` | `true` | Device MCP |
| `call_timeout_ms` | `30000` | |
| `discovery_timeout_ms` | `10000` | |
| `result_delivery` | `llm_then_tts` | Kết quả tool quay lại LLM trước khi đọc |
| `[[mcp.tool_policy]]` | `name`, `result_delivery = "direct_tts"` | Ghi đè theo tên tool; `direct_tts` chỉ đọc text thuần thành công |

### `[mcp.external]`

Server MCP phía server (Streamable HTTP), gắn vào Agent, snapshot một lần khi admit phiên.

| Khóa | Mẫu |
| --- | --- |
| `per_server_resolution_timeout_ms`, `overall_resolution_budget_ms` | `3000`, `5000` |
| `max_concurrent_calls_per_server` | `16` (dùng chung mọi phiên) |
| `limits.max_tools_per_server`, `max_tools_per_session` | `128`, `512` |
| `limits.max_tool_schema_bytes`, `max_tool_description_bytes`, `max_external_tool_result_bytes` | `16384`, `4096`, `16384` |
| `limits.max_pages_per_server` | `32` |
| `network.allowed_hosts` | `[]` (rỗng = mọi host; redirect không bao giờ được theo) |

Vượt giới hạn catalog thì từ chối, không cắt bớt.

## `[system_mcp]`, `[memory]`, `[wiki]`

| Mục | Khóa | Mẫu | Ý nghĩa |
| --- | --- | --- | --- |
| `[system_mcp]` | `enabled` | `false` | Công cụ quản trị chỉ đọc cho Studio Assistant |
| `[memory]` | `enabled` | `false` | Memory Vault theo Device; Device phải opt-in qua `memory_mode` |
| | `vault_dir` | `data/memory-vault` | |
| | `voice_summary_max_bytes` | `4000` | |
| | `max_facts_per_scope`, `max_fact_body_chars` | `500`, `2000` | |
| `[wiki]` | `enabled` | `false` | Knowledge Wiki |
| | `vault_dir` | `data/wiki-vault` | |
| | `template` | `research` | Template vault |
| `[wiki.sync]` | `enabled` | `false` | Đồng bộ git |
| | `remote_url`, `branch` | `git@github.com:<owner>/<repo>.git`, `main` | |
| | `ssh_key_path`, `known_hosts_path` | `docker/wiki-deploy-key`, `docker/github-known-hosts` | |
| | `author_name`, `author_email` | `Vela Server`, `vela@localhost` | |
| | `interval_min`, `debounce_sec`, `max_file_mb` | `5`, `30`, `50` | |
| `[wiki.mcp]` | `enabled` | `false` | Endpoint MCP cho client agent |
| | `path` | `/mcp/knowledge` | |
| | `allow_write` | `true` | |
| | `token`, `read_token`, `write_token` | (comment) | Xác thực bằng `Authorization: Bearer` hoặc `X-API-Key` |
| | `max_concurrency`, `call_timeout_ms`, `max_result_chars` | `16`, `30000`, `12000` | |

Không bật tất cả các mục này chỉ để chạy voice.

## Liên quan

[Getting started](../getting-started.md) · [Provider config bindings](../api/provider-config-bindings.md) · [README gốc](../../README.md)
