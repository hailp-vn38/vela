# Xử lý sự cố

Cách đọc: tìm triệu chứng, kiểm tra theo thứ tự. Công cụ chẩn đoán dùng chung: `/ready`, log (`docker compose logs` trong thư mục cài, Studio → System → Logs), `ws_auth` log (xem [observability](observability.md)).

## 1. Khởi động

| Triệu chứng | Nguyên nhân thường gặp | Cách xử lý |
| --- | --- | --- |
| Thoát ngay, log nêu tên khóa | Khóa cấu hình sai hoặc đã bị gỡ (`database.enabled`, `database.devices.admission_enabled`) | Xóa/đổi khóa theo [configuration.md](../reference/configuration.md) |
| Lỗi nạp ONNX Runtime | `runtime.onnx.library` sai đường dẫn hoặc sai kiến trúc (`.dylib` trên Linux) | Sửa đường dẫn hoặc `VOICE_ONNX_RUNTIME_LIB` |
| Thoát vì `jwt_secret` | `api.enabled = true` mà `jwt_secret` rỗng, dưới 32 ký tự, hoặc trùng `auth.token`/khóa System MCP | Sinh bí mật mới `openssl rand -hex 32` |
| Thoát vì asset enrollment | Bật `enrollment.transport = "websocket"` nhưng thiếu 11 WAV trong `prompt_assets_dir` | khôi phục `assets/enrollment/vi-VN/` từ repo hoặc đổi `transport = "ota"` |
| Thoát vì giới hạn tool | `llm.tools.*` bằng 0 hoặc ngoài khoảng hợp lệ (calls 1–32, rounds 1–8, budget 1–120000) | Sửa giá trị |
| Lâu, không `/ready` | Đang tải model lần đầu (mọi provider local khai báo) | Chờ; theo dõi log. Docker healthcheck chờ tới 30 phút |
| Lỗi tải model | Mạng, hết disk, file 0 byte | Xóa file lỗi trong `models/<KIND>/<provider>` rồi khởi động lại |
| `database is locked` / lỗi SQLite | Hai process cùng ghi, hoặc database trên NFS/SMB | Chỉ một process, đặt `data/` trên disk local; tăng `busy_timeout_ms` nếu nghẽn tạm |
| Không đọc được credential | Khóa đổi hoặc mất | Khôi phục đúng khóa; nếu không, nhập lại credential trong Studio |

## 2. Kết nối voice (WebSocket)

Tra log `ws_auth`: `reason_code` cho biết lý do từ chối mà không lộ token.

| HTTP | Ý nghĩa | Xử lý |
| --- | --- | --- |
| 400 `Protocol-Version, Device-Id and Client-Id are required` | Thiếu hoặc sai header (`Protocol-Version` phải là `1`) | Gửi đủ ba header |
| 400 `ambiguous protocol identity` / `duplicate protocol header` | Gửi cùng giá trị ở header và query, hoặc lặp header | Chỉ dùng một nơi, mỗi header một lần |
| 401 `invalid bearer token` | `Authorization` thiếu hoặc không phải `Bearer <auth.token>` | Khớp `[auth].token` (hoặc để rỗng khi test) |
| 401 `ticket required` / `invalid ticket` | Studio Assistant: ticket thiếu, hết hạn (30 giây) hoặc đã dùng | Xin ticket mới ở `POST /api/admin/assistant/ws-ticket` |
| 403 `device not admitted` | Device chưa tồn tại/enabled và enrollment tắt | Tạo Device trong Studio, enabled cả Agent |
| 403 `untrusted origin` | Origin của Studio không được tin | Truy cập qua địa chỉ local/private đúng, hoặc thêm `server.trusted_origins` |
| 429 `assistant capacity exceeded` | Quá số phiên Assistant | Đóng phiên cũ |
| 503 `agent profile unavailable` | Agent/Template/Provider chưa hợp lệ | Kiểm tra binding và sức khỏe provider |
| 503 `configured provider runtime is unavailable` | Provider local chưa nạp xong hoặc lỗi | Xem `providers/health`, log runtime; chờ `/ready` |
| 503 `server is shutting down` | Đang drain | Thử lại sau |

Sau handshake:

| Triệu chứng | Nguyên nhân | Xử lý |
| --- | --- | --- |
| Đóng `1002` ngay | Frame đầu không phải `hello`, sai audio profile | Gửi `hello` V1 đúng ([protocol](../reference/websocket-protocol-v1.md)) |
| Đóng `1009` | Frame vượt `websocket.max_frame_bytes` | Giảm kích thước frame; nâng giới hạn nếu cần |
| Đóng `1011` | Không khởi tạo được audio/profile | Xem log; kiểm tra provider |
| Đóng `1001` sau 5 phút im lặng | Idle Close (`idle_timeout_ms`) | Gửi hoạt động hoặc kết nối lại; `0` để tắt |
| Đóng `1008` | Quyền phiên bị thu hồi (System MCP, External MCP, speaker policy) | Kết nối lại sau khi thay đổi quyền |
| Đóng `1013` | Hàng đợi điều khiển đầy | Giảm tốc độ gửi lệnh |
| Kết nối mới đá kết nối cũ | Cùng Device ID chỉ một phiên | Dùng Device ID khác cho client khác |
| Không có audio trả lời | LLM/TTS lỗi hoặc còn placeholder; hoặc Opus không đúng 16 kHz/60 ms | Test provider trong Studio; kiểm tra chuẩn Opus |
| `tts` bị từ chối `rejected` | `direct_speech` quá 1 lần/giây hoặc `invalid_text` | Giảm tần suất, sửa nội dung |
| Phiên chậm lúc đầu | Cold load provider; admission chờ capacity | Bật `preload`, tăng `workers.*`, xem `limits.voice_admission_wait_ms` |

## 3. Studio và Admin API

| Triệu chứng | Xử lý |
| --- | --- |
| Không đăng nhập được | `api.enabled` bật chưa; `jwt_secret` hợp lệ chưa; mật khẩu mặc định `admin` cho DB mới; sai 5 lần bị khóa 60 giây |
| Bị đăng xuất liên tục | Token hết hạn (`api.token_ttl_secs`, mặc định 7 ngày) hoặc mật khẩu vừa đổi / `logout-all` |
| 401 sau khi đổi `jwt_secret` | Đăng nhập lại; token cũ không còn hợp lệ |
| Microphone không hoạt động | Cần HTTPS khi truy cập ngoài localhost ([deployment](deployment.md#5-mạng-https-và-microphone)) |
| Studio gọi API báo 502 (native) | Server chưa mở (đang tải model); đợi dòng `Server is up` |
| Mã lỗi `database_unavailable` | SQLite không mở được; kiểm tra quyền thư mục `data/` |
| Lỗi cần tra | Lấy `error.request_id` rồi tìm trong log |

## 4. Provider và MCP

| Triệu chứng | Xử lý |
| --- | --- |
| Provider remote lỗi 401/timeout | Kiểm tra `api_key`/`base_url`/`model` còn placeholder; dùng `POST /providers/{key}/test/*` |
| TTS local không tiếng | `delivery_mode`, model chưa tải, `workers.tts.max_workers` |
| ASR sai ngôn ngữ | Chọn adapter phù hợp (`sensevoice_multi` cho đa ngôn ngữ) |
| Provider thường bị loại | `replicas = "host_budget"` giới hạn số phiên TTS; hết capacity thì từ chối |
| External MCP không có tool | Discovery quá `overall_resolution_budget_ms`/`per_server_resolution_timeout_ms`, chưa duyệt tool, host ngoài `allowed_hosts`, hoặc vượt giới hạn catalog (bị từ chối, không cắt) |
| Tool chạy nhưng không nói kết quả | *Kết quả tool của thiết bị* và ngoại lệ theo tool ở **Hệ thống → Cài đặt hệ thống**; "đọc nguyên kết quả" chỉ đọc text thuần thành công |
| Lượt bị kết thúc vì tool | Vượt giới hạn tool ở **Hệ thống → Cài đặt hệ thống** → *Hội thoại*; không có kết quả tool giả khi vượt trần |
| LLM Gateway báo `reauth_required` | Đăng nhập lại tài khoản trong Studio; thường sau import khác khóa |

## 5. Tác vụ nền, Wiki, Memory, Crawl

| Triệu chứng | Xử lý |
| --- | --- |
| Job không chạy | *Agent nền* chưa bật ở **Hệ thống → Cài đặt hệ thống**; LLM mặc định của server hoặc LLM chọn ở Jobs → Settings (thiếu cả hai: `MODEL_NOT_CONFIGURED`); `tasks.owner.lock` còn do process cũ giữ |
| Hai process cùng `[orchestrator].store_dir` | Chỉ một owner; dừng bản còn lại |
| Wiki trống/tìm kiếm cũ | *Knowledge Wiki* chưa bật ở **Hệ thống → Cài đặt hệ thống**; `POST /knowledge/index/rebuild` |
| Git sync lỗi | Deploy key (`ssh_key_path`), `known_hosts_path`, quyền `600`, `remote_url`/`branch` ([wiki-git-sync-deploy-key](../knowledge/wiki-git-sync-deploy-key.md)) |
| Memory không ghi | Phải bật cả *Memory* ở **Hệ thống → Cài đặt hệ thống** và `memory_mode` của Device |
| Crawl báo `Unavailable` | Role browser chưa cấu hình hoặc không tới được endpoint CDP ([deployment](deployment.md#4-browser-crawl-site-auth)) |
| Crawl không mở trang nội bộ | Container browser chặn mạng private (có chủ đích) |

## 6. Docker

| Triệu chứng | Xử lý |
| --- | --- |
| `permission denied` ghi `data/` | Đặt `APP_UID`/`APP_GID`, `chown` thư mục; với rootless Docker `install.sh` ghi `0:0` vào `.env` |
| Cổng 8080 bận | Chạy lại `install.sh --port 8082` hoặc sửa `WEB_PORT` trong `.env` |
| Mount `credential-keys.json` lỗi | Chạy lại `install.sh` để tạo file còn thiếu |
| `install.sh` báo `permission denied` với Docker | `sudo usermod -aG docker $USER`, đăng nhập lại |
| Service rootless không lên sau logout | `sudo loginctl enable-linger $USER` |
| yt-dlp hỏng | Nâng cấp lên release mới (chạy lại `install.sh`) |

## 7. Thu thập thông tin khi báo lỗi

- Phiên bản (`VERSION`, commit), cách chạy (native/Docker), hệ điều hành/kiến trúc.
- Đoạn log quanh sự cố (đã che token), `request_id`, `session_id`.
- Kết quả `/ready` và `GET /api/admin/providers/health`.
- Phần cấu hình liên quan đã **xóa** mọi khóa/token.

Lỗ hổng bảo mật: [SECURITY.md](../../SECURITY.md), không đăng công khai.
