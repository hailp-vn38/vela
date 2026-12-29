# Admin API

Danh mục endpoint quản trị, đối chiếu từ `crates/vela-server/src/app/admin/router.rs`. Tài liệu này liệt kê **đường dẫn, phương thức và mục đích**; schema request/response chi tiết của từng nhóm nằm trong mã (`app/admin/<nhóm>/`), [Postman collection](../api/00-all-apis.postman_collection.json) và các tài liệu chuyên đề được trỏ tới bên dưới. Hệ thống tự mô tả (`/api/admin/*`) là bề mặt cho Vela Studio; Inference API (`/v1`) là bề mặt riêng.

## 1. Quy ước

- **Base:** `/api/admin`. Chỉ mount khi `[api].enabled = true`.
- **Xác thực:** `Authorization: Bearer <Admin Web Token>`. Lấy token bằng `POST /auth/login`. Chỉ nhóm `auth` công khai; phần còn lại cần token.
- **Lỗi:** `{"error": {"code": "<mã_chuỗi>", "request_id": "…"}}`; mã như `database_unavailable`, `invalid_query`, `system_metrics_unavailable`. Dùng `request_id` để tra log.
- **Khóa tài nguyên:** `{key}` là khóa ổn định theo tên (Agent, Template, Provider, MCP server, Speaker) với ký tự `[a-z0-9_]` tối đa 64 byte; `{id}` là ID do server cấp.
- **Phương thức:** `GET` đọc, `POST` tạo/hành động, `PUT` thay thế, `PATCH` cập nhật một phần, `DELETE` xóa.
- **Thời gian thực (SSE):** `jobs/stream`, `notifications/stream`, `system/logs/stream`, `system/live`, `knowledge/events` (gửi `Accept: text/event-stream`, có keepalive; bị cắt khi token bị thu hồi).
- **Cache:** các phản hồi nhạy cảm đặt `Cache-Control: no-store`.
- Việc bật/tắt nhóm phụ thuộc tính năng ở **Hệ thống → Cài đặt hệ thống**: `knowledge/*` cần Knowledge Wiki, `memory/*` cần Memory, v.v.; nhóm tắt trả lỗi thay vì ẩn route (kiểm tra mã lỗi).

## 2. Xác thực

| Phương thức | Đường dẫn | Mục đích |
| --- | --- | --- |
| GET | `/auth/status` | Trạng thái đăng nhập bằng mật khẩu, cờ buộc đổi mật khẩu (công khai) |
| POST | `/auth/login` | Body `{"password": "…"}`; trả `{token, token_type, expires_at, must_change_password}`. Giới hạn 5 lần sai/60 giây |
| POST | `/auth/password` | Đổi mật khẩu: `{current_password, new_password}` (≥ 8 ký tự); vô hiệu mọi token cũ |
| POST | `/auth/logout-all` | Thu hồi mọi token |
| POST | `/auth/password-login` | Bật/tắt đăng nhập bằng mật khẩu: `{enabled, current_password}` |

Token là JWT HS256 mang `iat`, `exp`, `rev`; hạn mặc định 7 ngày (`api.token_ttl_secs`). Đổi mật khẩu tăng `rev` nên token cũ mất hiệu lực.

## 3. Agents, Templates

| Phương thức | Đường dẫn | Mục đích |
| --- | --- | --- |
| GET, POST | `/agents` | Liệt kê, tạo Agent |
| GET, PATCH, DELETE | `/agents/{key}` | Đọc, sửa, xóa |
| PUT | `/agents/{key}/default-template/{template_key}` | Đặt Template mặc định |
| GET | `/agents/{key}/templates` | Template của Agent |
| PUT, DELETE | `/agents/{key}/templates/{template_key}` | Gán/gỡ Template |
| GET, POST | `/templates` | Liệt kê, tạo Template |
| GET, PATCH, DELETE | `/templates/{key}` | Đọc, sửa, xóa |
| GET | `/templates/{key}/agents` | Agent dùng Template |
| GET | `/templates/{key}/providers` | Provider bindings |
| PUT, DELETE | `/templates/{key}/providers/{provider_type}` | Gán/gỡ binding VAD/ASR/LLM/TTS |

Xem [provider-config-bindings](../api/provider-config-bindings.md).

## 4. Providers và kiểm thử

| Phương thức | Đường dẫn | Mục đích |
| --- | --- | --- |
| GET, POST | `/providers` | Liệt kê, tạo |
| GET, PATCH, DELETE | `/providers/{key}` | Đọc, sửa, xóa |
| GET | `/providers/health` | Sức khỏe tất cả |
| POST | `/providers/{key}/health/check` | Kiểm tra ngay |
| GET | `/providers/{key}/usage`, `/llm-usage` | Lượng dùng LLM |
| GET | `/providers/{key}/templates` | Template đang dùng |
| POST | `/providers/{key}/prepare` | Chuẩn bị model/runtime |
| POST | `/providers/{key}/test/{llm,tts,asr,vad}` | Kiểm thử provider đã lưu |
| POST | `/provider-tests/{llm,tts,asr}` | Kiểm thử bản nháp trước khi lưu |
| GET | `/providers/{key}/capabilities` | Khả năng của provider |
| GET | `/provider-adapters`, `/provider-adapters/{adapter}` | Danh mục adapter |
| POST | `/provider-adapters/{adapter}/capabilities/discover` | Khám phá khả năng |

Xem [live-testing](../api/live-testing.md).

## 5. LLM Gateway

| Phương thức | Đường dẫn | Mục đích |
| --- | --- | --- |
| GET | `/llm-gateway/vendors` | Nhà cung cấp |
| GET | `/llm-gateway/pools/{vendor}` | Pool của nhà cung cấp |
| GET | `/llm-gateway/pools/{vendor}/upstream-models` | Model do chính nhà cung cấp trả về |
| POST | `/llm-gateway/pools/{vendor}/models` | Thêm model |
| PATCH, DELETE | `/llm-gateway/pools/{vendor}/models/{provider_key}` | Sửa/xóa model |
| GET | `/llm-gateway/accounts` | Tài khoản |
| PATCH, DELETE | `/llm-gateway/accounts/{account_key}` | Sửa/xóa |
| POST | `/llm-gateway/accounts/{account_key}/refresh` | Làm mới token |
| GET, POST | `/llm-gateway/accounts/{account_key}/quota` | Đọc/làm mới quota |
| POST | `/llm-gateway/accounts/{account_key}/clear-cooldown` | Xóa cooldown |
| GET | `/llm-gateway/quotas` | Quota tổng hợp |
| POST | `/llm-gateway/oauth/start` | Bắt đầu OAuth |
| GET | `/llm-gateway/oauth/callback` | Callback OAuth |
| POST | `/llm-gateway/oauth/sessions/{session_id}/{complete,poll}` | Hoàn tất/hỏi trạng thái |

## 6. Devices, enrollment, history, speak

| Phương thức | Đường dẫn | Mục đích |
| --- | --- | --- |
| GET, POST | `/devices` | Liệt kê, tạo Device |
| GET, PATCH, DELETE | `/devices/{device_id}` | Đọc, sửa, xóa |
| POST | `/devices/{device_id}/speak` | Đọc nguyên văn qua TTS (1 yêu cầu/giây/Device) |
| POST | `/device-enrollments/claim` | Claim mã sáu chữ số, gán Device vào Agent |
| GET | `/history` | Transcript |
| POST | `/history/purge` | Xóa theo phạm vi |

Xem [device-presence](../api/device-presence.md).

## 7. Speakers

| Phương thức | Đường dẫn | Mục đích |
| --- | --- | --- |
| GET | `/speaker-recognition` | Tóm tắt trạng thái |
| GET, POST | `/speakers` | Liệt kê, tạo |
| GET, PATCH, DELETE | `/speakers/{key}` | Đọc, sửa, xóa |
| PUT | `/speakers/{key}/voiceprint` | Ghi voiceprint |
| POST | `/speakers/{key}/voiceprint/purge` | Xóa voiceprint |
| POST | `/speakers/captures`, `/speakers/from-capture` | Quick capture và tạo speaker từ capture |
| GET, PUT | `/agents/{key}/speaker-policy` | Policy theo Agent |
| GET | `/agents/{key}/speakers` | Speaker của Agent |
| PUT, DELETE | `/agents/{key}/speakers/{speaker_key}` | Gán/gỡ |

## 8. MCP và tool allow-list

| Phương thức | Đường dẫn | Mục đích |
| --- | --- | --- |
| GET, POST | `/mcp-servers` | External MCP servers |
| GET, PATCH, DELETE | `/mcp-servers/{key}` | Đọc, sửa, xóa |
| POST | `/mcp-servers/{key}/test/{connection,discover}` | Kiểm thử server đã lưu |
| POST | `/mcp-tests/{connection,discover}` | Kiểm thử bản nháp |
| GET | `/agents/{key}/mcp-bindings` | Binding của Agent |
| PUT, DELETE | `/agents/{key}/mcp-bindings/{server_key}` | Gán/gỡ |
| GET, PUT | `/agents/{key}/tool-allowlist` | Allow-list tool |
| GET, PUT | `/system-mcp/grants` | Quyền System MCP |
| GET | `/system-mcp/change-requests` | Yêu cầu thay đổi chờ duyệt |
| POST | `/system-mcp/change-requests/{id}/{confirm,reject}` | Duyệt/từ chối |
| POST | `/system-mcp/token-revocations` | Thu hồi token System MCP |
| GET, PUT | `/system-mcp/knowledge` | Cấu hình Knowledge MCP |
| POST, DELETE | `/system-mcp/knowledge/tokens`, `/…/tokens/{id}` | Tạo/xóa token Knowledge MCP |

Xem [system-mcp](../api/system-mcp.md), [tool-allowlist](../api/tool-allowlist.md).

## 9. Jobs (tác vụ nền)

| Phương thức | Đường dẫn | Mục đích |
| --- | --- | --- |
| GET, POST | `/jobs` | Liệt kê, tạo |
| GET, DELETE | `/jobs/{id}` | Chi tiết, xóa (chỉ Admin) |
| POST | `/jobs/batch-delete` | Xóa hàng loạt |
| GET | `/jobs/{id}/events`, `/jobs/{id}/history` | Sự kiện, lịch sử |
| POST | `/jobs/{id}/{followup,cancel,resume,retry}` | Hành động |
| POST | `/jobs/{id}/invocations/{invocation_id}/resolve` | Giải quyết yêu cầu duyệt |
| GET | `/jobs/{id}/artifacts/{artifact_id}`, `/artifacts` | Artifacts |
| GET | `/jobs/stream` | SSE |
| GET, PUT | `/background/settings` | Provider và cấu hình Agent nền; `runtime_ready` cho biết đang chạy. Bật/tắt ở `/system/settings/features` |
| GET | `/background/recipes` | Task Recipes |
| POST, DELETE | `/background/agents`, `/background/agents/{id}` | Sub-agent |
| GET, PUT, DELETE | `/background/skills/{id}` | Skills |

Các route `/jobs*` và `/background/settings` được giữ để tương thích Studio, phản chiếu Task của crate `orchestrator` ([ADR 0194](../adr/0194-background-tasks-orchestrator.md)).

## 10. Knowledge (Wiki) và Memory

| Phương thức | Đường dẫn | Mục đích |
| --- | --- | --- |
| GET | `/knowledge/tree`, `/knowledge/graph`, `/knowledge/index` | Cây, đồ thị, tình trạng index |
| POST | `/knowledge/index/rebuild` | Dựng lại index |
| GET, POST | `/knowledge/pages`; GET, PUT `/knowledge/pages/{id}` | Trang |
| POST | `/knowledge/pages/{id}/{publish,move}` | Xuất bản, di chuyển |
| GET, POST | `/knowledge/sources`; GET `/knowledge/sources/{id}` | Nguồn |
| POST | `/knowledge/sources/{id}/analyze` | Phân tích nguồn |
| GET, POST, PUT | `/knowledge/raw/files`; POST `/knowledge/raw/{batch,import-source,move}` | Raw files |
| POST | `/knowledge/folders` | Tạo thư mục |
| GET, POST | `/knowledge/quarantined-sources`, `…/release` | Nguồn cách ly |
| POST | `/knowledge/ask` | Hỏi Wiki |
| GET | `/knowledge/conversations`; GET, PATCH, DELETE `/knowledge/conversations/{id}` | Hội thoại Wiki Chat |
| GET | `/knowledge/charts/{*path}` | Biểu đồ nhúng |
| GET, POST, PUT, DELETE | `/knowledge/sync` | Trạng thái, chạy một lần, lưu cấu hình, tắt git sync |
| POST | `/knowledge/sync/deploy-key`, `/knowledge/sync/test` | Tạo deploy key, thử kết nối |
| GET | `/knowledge/events` | SSE |
| GET, POST | `/memory/facts`; GET, PUT `/memory/facts/{id}` | Fact |
| POST | `/memory/facts/{id}/{forget,discard,pin}` | Quên, bỏ, ghim |
| GET, POST | `/memory/profile`; GET `/memory/summary`, `/memory/index` | Hồ sơ, tóm tắt, index |
| POST | `/memory/index/rebuild` | Dựng lại index |

Xem [knowledge-wiki-chat](../api/knowledge-wiki-chat.md), [knowledge-git-sync](../api/knowledge-git-sync.md).

## 11. Notifications và reminders

| Phương thức | Đường dẫn | Mục đích |
| --- | --- | --- |
| GET | `/notifications`, `/notifications/stream` | Hộp thư, SSE |
| POST | `/notifications/{read,purge}` | Đánh dấu đã đọc, dọn |
| DELETE | `/notifications/{id}` | Xóa |
| GET, PUT | `/notifications/settings` | Cài đặt |
| POST | `/notifications/channels/{channel}/test` | Thử kênh |
| GET | `/agents/{key}/reminders` | Reminder theo Agent |
| GET, POST | `/devices/{device_id}/reminders`, `/agents/{key}/devices/{device_id}/reminders` | Liệt kê, tạo |
| PATCH | `…/reminders/{reminder_id}` | Sửa |
| POST | `…/reminders/{reminder_id}/cancel` | Hủy |
| GET, PATCH | `/agents/{key}/reminder-policy` | Policy |

## 12. Crawl

| Phương thức | Đường dẫn | Mục đích |
| --- | --- | --- |
| GET, POST | `/crawl/flows` | Liệt kê, tạo flow |
| GET, PUT, DELETE | `/crawl/flows/{flow_id}` | Đọc, thay, xóa |
| PUT | `/crawl/flows/{flow_id}/enabled` | Bật/tắt |
| PUT | `/crawl/flows/{flow_id}/credential` | Đặt credential |
| POST | `/crawl/flows/{flow_id}/cookies` | Nhập cookie |
| POST | `/crawl/flows/{flow_id}/run` | Chạy ngay |
| GET | `/crawl/flows/{flow_id}/runs` | Lịch sử chạy |

Hướng dẫn: [web-crawl](../guides/web-crawl.md).

## 13. Inference API (quản trị)

| Phương thức | Đường dẫn | Mục đích |
| --- | --- | --- |
| GET | `/inference-api/status`, `/usage`, `/models` | Trạng thái, lượng dùng, model |
| GET, POST | `/inference-api/keys` | Liệt kê, tạo API key |
| PATCH, DELETE | `/inference-api/keys/{id}` | Sửa, xóa |
| PUT, DELETE, POST | `/inference-api/models/{provider_key}/alias` | Quản lý alias model |

Bề mặt gọi model (`/v1`): [inference-api](../api/inference-api.md).

## 14. System và Studio Assistant

| Phương thức | Đường dẫn | Mục đích |
| --- | --- | --- |
| GET | `/system` | Tóm tắt trạng thái |
| GET | `/system/resources` | CPU/RAM/disk |
| GET | `/system/live` | SSE snapshot |
| GET | `/system/logs`, `/system/logs/stream` | Log trong RAM, SSE |
| GET | `/system/audit-logs` | Audit mutation |
| GET | `/system/backup/export` | Xuất backup |
| POST | `/system/backup/inspect`, `/system/backup/import` | Kiểm tra, nhập backup |
| GET, PUT | `/system/assistant-device` | Virtual Device của Assistant |
| PUT | `/system/assistant-device/reminder-target` | Đích reminder |
| POST | `/assistant/ws-ticket` | Ticket WS một lần |
| POST | `/assistant/push-credentials` | Credential push cho trình duyệt |

Xem [system](../api/system.md), [studio-assistant](../api/studio-assistant.md), [backup](../operations/backup-restore-upgrade.md), [observability](../operations/observability.md).

## 15. News

| Phương thức | Đường dẫn | Mục đích |
| --- | --- | --- |
| GET | `/news/articles?topic=&source=&q=&page=` | Liệt kê, lọc và tìm bài |
| GET | `/news/articles/{id}` | Chi tiết Markdown, `ai_summary` và `detail_status`; chờ dịch nếu chưa có bản dịch. `?translate=false` trả ngay bản gốc kèm `translation_pending` |
| POST | `/news/refresh` | Yêu cầu lượt thu thập mới; trả 202 và `run_id` hiện có, hoặc `null` nếu lượt chưa bắt đầu |
| GET | `/news/runs/latest` | Trạng thái lượt thu thập gần nhất |
| GET, POST | `/news/sources` | Liệt kê, thêm nguồn RSS |
| POST | `/news/sources/test` | Thử URL RSS trước khi lưu |
| PUT, DELETE | `/news/sources/{id}` | Sửa hoặc xóa nguồn |
| GET, POST | `/news/topics` | Liệt kê, thêm chủ đề |
| PUT, DELETE | `/news/topics/{id}` | Sửa hoặc xóa chủ đề |
| GET, PUT | `/news/settings` | Lịch, múi giờ, ngôn ngữ đích, bật/tắt LLM, `llm_provider` (rỗng = LLM mặc định; key không có trong `/news/llm-providers` trả 400) |
| GET | `/news/llm-providers` | Các LLM chat (config và database) News có thể dùng để dịch: `key` (provider ref), `name`, `model`, `is_default` |

Tất cả route News yêu cầu Admin Web Token. `POST /news/refresh` trả `503 news_scheduler_unavailable` nếu scheduler chưa chạy hoặc server đang dừng. CRUD nguồn, chủ đề và settings không dùng `If-Match` và không ghi vào central `admin_audit_events`; đây là ngoại lệ có chủ đích vì dữ liệu nằm trong `news.sqlite` riêng và không chứa credential/quyền truy cập. Cập nhật đồng thời dùng lần ghi sau cùng. Xem [ADR 0199](../adr/0199-news-and-web-collection.md) và [Flow 18](../flows/18-news.md). Các request có trong Postman collection.

## 16. Firmware

Tải bản lên, chọn bản cho thiết bị và theo dõi: [cập nhật firmware](../guides/firmware-update.md#5-api).

## 17. Gọi thử

```bash
BASE=http://127.0.0.1:8000/api/admin
TOKEN=$(curl -s $BASE/auth/login -H 'content-type: application/json' \
  -d '{"password":"<mật khẩu>"}' | python3 -c 'import sys,json;print(json.load(sys.stdin)["token"])')
curl -s -H "Authorization: Bearer $TOKEN" $BASE/system
```

Khi chạy qua nginx/web UI, thay `BASE` bằng `http://127.0.0.1:8080/api/admin`.
