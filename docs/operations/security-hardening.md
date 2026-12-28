# Bảo mật và hardening

Tài liệu cho người vận hành. Chính sách báo lỗ hổng: [SECURITY.md](../../SECURITY.md). Lý do thiết kế nằm trong ADR được trích ở từng mục.

## 1. Bản đồ xác thực

| Bề mặt | Cơ chế | Cấu hình |
| --- | --- | --- |
| Voice WS `/voice/v1/` (Device vật lý) | Header `Authorization: Bearer <token>` + Device phải được admit từ database | `[auth].token` |
| Voice WS (Studio Assistant, Virtual Device) | Ticket một lần (hết hạn 30 giây) + Origin tin cậy, **không** fallback sang bearer | `POST /api/admin/assistant/ws-ticket` |
| Admin API `/api/admin/*` | `Authorization: Bearer <Admin Web Token>` (JWT HS256) | `[api].enabled`, `api.jwt_secret`, `api.token_ttl_secs` (mặc định 7 ngày) |
| Inference API `/v1` | API key do Admin tạo | **Hệ thống → Cài đặt hệ thống** → *Inference API* |
| System MCP | JWT riêng, quyền do Admin cấp | **Hệ thống → Cài đặt hệ thống** → *System MCP*, `VOICE_SYSTEM_MCP_JWT_KEY` |
| Knowledge MCP `/mcp/knowledge` | `Authorization: Bearer` hoặc `X-API-Key`; token đọc/ghi tách biệt | `[wiki.mcp]` |
| OTA `/voice/ota/` | Công khai, nhưng trả kết quả theo trạng thái admission của Device | Enrollment |
| Tin tức `/voice/news`, `/voice/news/photos/{id}` | Không cần token, nhưng `Device-Id` phải đã đăng ký và đang bật | Admission |

Ba bí mật `auth.token`, `api.jwt_secret`, khóa JWT System MCP **phải khác nhau**; server từ chối cấu hình trùng. Bearer so sánh bằng hàm thời gian không đổi.

## 2. Hardening khi triển khai

**Mạng**
- Giữ `server.bind` ở `127.0.0.1` và công khai qua reverse proxy/web UI. Trong Compose, backend không publish cổng.
- Không mở cổng 8000 trực tiếp ra Internet. Nếu cần truy cập từ xa, dùng VPN (Tailscale) hoặc proxy TLS.
- Proxy: bật HTTPS, chuyển `Upgrade` cho WS, tắt/che query của `/voice/v1/` trong access log (ticket và `authorization` browser nằm ở query).
- `[mcp.external.network].allowed_hosts` để giới hạn đích của External MCP; server không theo redirect.
- Mosquitto/MQTT: dùng TLS (`8883`) và ACL tách tài khoản server/client ([push setup](../device-push-mqtt-setup.md)).

**Danh tính và quyền**
- Đổi Admin Password mặc định `admin` ngay (Studio buộc ở lần đầu). Mật khẩu ≥ 8 ký tự. Đăng nhập sai bị giới hạn (5 lần/60 giây). Đổi mật khẩu hoặc `logout-all` vô hiệu mọi token cũ.
- Đặt `auth.token` khi voice endpoint ra ngoài LAN. Rỗng nghĩa là không kiểm bearer, dù Device vẫn phải qua admission.
- Giữ `database.devices.auto_register = false`. Không bật cùng enrollment.
- Cấp quyền System MCP tối thiểu; thay đổi cần xác nhận qua change-request.
- Duyệt từng tool External MCP; dùng `agents/{key}/tool-allowlist` ([tool-allowlist](../api/tool-allowlist.md)).
- Speaker recognition chỉ để cá nhân hóa, không xác thực; đừng dựa vào nó để cấp quyền.

**Bí mật**
- `config.toml`, `docker/secrets.env`, `docker/credential-keys.json`, `docker/wiki-deploy-key` nằm trong `.gitignore`; đặt quyền `600`.
- Đặt token/password nhạy cảm qua biến môi trường (`VOICE_*`) thay vì ghi trong `config.toml` khi có thể.
- Khóa credential (AES-256-GCM) lưu **tách** database và tách backup của database. Xoay khóa: thêm phiên bản mới, giữ phiên bản cũ đến khi bản ghi được ghi lại.
- Log và audit không chứa token hay credential; đừng dán `secrets.env` vào ticket/issue.

**Dữ liệu và riêng tư**
- Transcript mặc định tắt. Bật ở **Hệ thống → Cài đặt hệ thống** → *Lưu hội thoại* thì đặt luôn số ngày giữ; có thể xóa theo phạm vi qua `POST /api/admin/history/purge`.
- Memory mặc định tắt và chỉ hiệu lực khi bật cả deployment và Device (`memory_mode`).
- Backup chứa dữ liệu hội thoại và credential mã hóa: bảo vệ như database gốc.

**Runtime**
- Docker: chạy UID không phải root khi có thể (`APP_UID`/`APP_GID`), image không chứa secret, mount file khóa chỉ đọc.
- Browser: mỗi role CDP (`crawl`, `site_auth`) chạy container riêng, network `internal`, chặn mạng private.
- SQLite: một process, filesystem local, quyền thư mục `data/` chỉ cho user chạy server.

## 3. Mã đóng kết nối liên quan bảo mật

`1008` khi snapshot bảo mật mà phiên giữ bị thu hồi (System MCP grant, External MCP tool, speaker policy): phiên bị ngắt ngay và không dispatch tool mới. Admin mutation gọi cơ chế này nên thay đổi quyền có hiệu lực tức thì với phiên đang chạy.

## 4. Audit

Mutation quản trị ghi `admin_audit_events` (tối thiểu, không chứa bí mật). Đọc qua `GET /api/admin/system/audit-logs` (phân trang). Xem [ADR 0058](../adr/0058-minimal-admin-mutation-audit.md).

## 5. Checklist

- [ ] Admin Password đã đổi; `jwt_secret` ngẫu nhiên, khác `auth.token` và khóa System MCP
- [ ] `auth.token` được đặt nếu truy cập từ ngoài LAN
- [ ] HTTPS ở proxy; query `/voice/v1/` không bị log
- [ ] Khóa credential backup tách biệt, quyền `600`
- [ ] `allowed_hosts` của External MCP phù hợp; tool đã duyệt
- [ ] Transcript/Memory chỉ bật khi cần, có retention
- [ ] Container không chạy root khi có thể; backend không publish cổng
- [ ] Không có secret trong git (`git status` sạch với `config.toml`, `secrets.env`, file khóa)

## Tham khảo

[ADR 0051](../adr/0051-separate-authenticated-admin-api.md) · [ADR 0083](../adr/0083-admin-managed-resource-credentials.md) · [ADR 0056](../adr/0056-external-mcp-outbound-network-policy.md) · [ADR 0024](../adr/0024-privacy-by-default.md) · [Cấu hình](../reference/configuration.md)
