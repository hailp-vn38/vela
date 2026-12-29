# Hướng dẫn dùng Vela Studio

Vela Studio (`apps/admin-web`) là giao diện quản trị Vue 3. Tài liệu này là **bản đồ trang và quy trình thường dùng** cho người vận hành. Chi tiết kỹ thuật (kiến trúc, cache, API wrapper) nằm ở [apps/admin-web/docs/](../../apps/admin-web/docs/README.md), được rà soát ngày 2026-10-09 nên có thể thiếu các trang mới (LLM Gateway, Inference API, thông báo, Wiki Chat...). Tài liệu này chưa kèm ảnh chụp màn hình.

## 1. Truy cập

| Cách chạy | Địa chỉ |
| --- | --- |
| Dev (`npm run dev`) | `http://127.0.0.1:5173` (proxy tới backend `:8000`) |
| Gói native / Docker | `http://<host>:8080` |

Điều kiện: `[api].enabled = true` và `api.jwt_secret` hợp lệ ([getting-started](../getting-started.md)). Microphone (Studio Assistant) cần HTTPS khi truy cập ngoài localhost ([deployment](../operations/deployment.md#6-mạng-https-và-microphone)).

**Đăng nhập** (`/login`): nhập Admin Password. Database mới có mật khẩu `admin`; Studio buộc đổi ngay ở `/change-password` (≥ 8 ký tự). Token hết hạn sau 7 ngày mặc định; đổi mật khẩu hoặc "đăng xuất khắp nơi" vô hiệu mọi token.

## 2. Bản đồ trang

| Mục | Đường dẫn | Dùng để | Hướng dẫn liên quan |
| --- | --- | --- | --- |
| Tổng quan | `/overview` | Trạng thái chung | [observability](../operations/observability.md) |
| Devices | `/devices`, `/devices/:id` | Thêm/sửa Device, claim mã enrollment, phát thử, xem presence | [device-enrollment](device-enrollment-and-admission.md) |
| Firmware | `/firmware` | Tải bản build lên, chọn bản cho thiết bị, nạp USB | [firmware-update](firmware-update.md) |
| Agents | `/agents`, `/agents/:id` | Persona, Template mặc định, MCP, tool allow-list, speaker policy, reminder policy | [mcp](mcp.md), [speaker-recognition](speaker-recognition.md) |
| Templates | `/templates`, `/templates/:id` | Gói provider binding VAD/ASR/LLM/TTS/speaker | [providers](providers.md) |
| Providers | `/providers`, `/providers/create`, `/providers/:key` | Tạo, test, health, usage provider | [providers](providers.md) |
| LLM Gateway | `/llm-gateway` (`pools`, `accounts`, `models`, `quotas`, `connect`) | Tài khoản OAuth, pool, model, quota | [llm-gateway](llm-gateway.md) |
| Inference API | `/inference-api` (`keys`, `usage`) | API key và alias model cho client ngoài | [inference-api](../api/inference-api.md) |
| External MCP | `/mcp`, `/mcp/:key` | Khai báo, test, discover server MCP | [mcp](mcp.md) |
| Speakers | `/speakers`, `/speakers/:key` | Hồ sơ người nói, enrollment | [speaker-recognition](speaker-recognition.md) |
| Jobs | `/jobs`, `/jobs/:id`, `/artifacts` | Tạo job/recipe, timeline, follow-up, artifacts | [jobs-and-skills](jobs-and-skills.md) |
| Cài đặt Jobs | `/jobs/settings` (`providers`, `agents`, `skills`) | Trạng thái agent nền (bật/tắt ở Cài đặt hệ thống), provider, Sub-Agent, Skills | [jobs-and-skills](jobs-and-skills.md) |
| Knowledge | `/knowledge` | Cây Wiki, soạn trang, đồ thị, Wiki Chat, sync git | [knowledge-wiki](knowledge-wiki.md) |
| Tin tức | `/news`, `/news/settings` | Đọc tin, làm mới, quản lý nguồn và lịch | [Flow 18](../flows/18-news.md) |
| Memory | `/memory` | Fact theo Device | [memory](memory.md) |
| System | `/system` (`settings`, `monitor`, `runtime`, `assistant`, `backup`, `transport`, `mcp`, `notifications`, `security`, `logs`) | Cài đặt hệ thống, giám sát, runtime provider, Studio Assistant, backup, thông báo, bảo mật, log | [operations/](../operations/) |

Thanh bên gom các mục trên; trang không tồn tại chuyển về `/overview`.

> **Chưa có trang trong Studio:** quản lý Crawl Flow ([web-crawl](web-crawl.md)) hiện chỉ qua Admin API (`/api/admin/crawl/*`), và `history` (transcript) chỉ qua API.

## 3. Quy trình thường dùng

### 3.1. Chạy cuộc trò chuyện đầu tiên
1. **Providers**: kiểm LLM/TTS đã cấu hình hoặc tạo provider mới, bấm Test.
2. **Agents → tạo Agent** (enabled). Tùy chọn gắn **Template**.
3. **Devices → thêm Device** với Device ID đúng client gửi, chọn Agent, enabled.
4. **System → Assistant**: bật Virtual Device để nói chuyện ngay trong trình duyệt.

### 3.2. Đổi giọng/mô hình cho một Agent
**Templates** → mở Template → đổi binding provider (cần revision hiện tại, UI tự xử lý `If-Match`) → các phiên mới áp dụng, phiên đang chạy giữ bản cũ.

### 3.3. Thêm công cụ ngoài (External MCP)
**External MCP** → thêm server → Test connection/discover → **Agents → MCP bindings** gắn server → **Tool allow-list** duyệt từng tool. Tool chưa duyệt không bao giờ tới LLM.

### 3.4. Theo dõi một job nền
**Jobs → Tạo job** (Tự do hoặc chọn Recipe) → vào `/jobs/:id` xem cây thực thi, sự kiện, follow-up, tải artifact.

### 3.5. Xây Wiki
**Knowledge**: bật *Knowledge Wiki* ở **Hệ thống → Cài đặt hệ thống**, tải nguồn lên `sources/`, theo dõi Auto-Flow, hỏi bằng Wiki Chat (cần đặt LLM Wiki Chat trong cài đặt Jobs).

### 3.6. Sao lưu và khôi phục
**System → Backup**: xuất bundle/snapshot, kiểm tra (inspect), nhập. Nhớ sao chép riêng khóa credential, Wiki/Memory vault và Task store ([backup](../operations/backup-restore-upgrade.md)).

### 3.7. Điều tra sự cố
**System → Logs** (lọc theo session, turn, request ID), **Monitor** (tài nguyên và trạng thái), **Runtime** (provider runtime), **Security** (System MCP và grants) ([troubleshooting](../operations/troubleshooting.md)).

## 4. Quy ước giao diện

- **Revision/CAS:** sửa tài nguyên dùng `If-Match`; nếu có người khác vừa sửa, Studio báo xung đột (409) và cần tải lại.
- **Provider từ `config.toml`** hiển thị chỉ đọc (sửa/xóa bị từ chối); chỉ bind/gỡ khỏi Template được.
- **Xóa có điều kiện:** tài nguyên còn được tham chiếu cần gỡ liên kết trước ([ADR 0192](../adr/0192-database-secrets-privacy-and-backup.md)).
- **Credential** chỉ nhập, không bao giờ hiển thị lại.
- **SSE:** Jobs, Notifications, Logs, System live cập nhật theo thời gian thực và tự đóng khi token bị thu hồi.
- **Thông báo:** cấu hình kênh Telegram/Zalo ở System → Notifications ([notifications-reminders-push](notifications-reminders-push.md)).

## 5. Phát triển Studio

Cài đặt, lệnh và test: [apps/admin-web/docs/development.md](../../apps/admin-web/docs/development.md). Test qua wrapper: `scripts/agent-test.sh web test|typecheck|build|e2e`.
