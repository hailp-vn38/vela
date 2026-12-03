# Chính sách bảo mật

## Báo cáo lỗ hổng

Không mở issue công khai cho lỗ hổng bảo mật. Hãy gửi báo cáo riêng cho người bảo trì (liên hệ qua kênh riêng mà chủ repo cung cấp, ví dụ GitHub Security Advisories nếu đã bật). Nội dung nên có: phiên bản/commit, bước tái hiện, tác động, và đề xuất sửa nếu có. Không đưa credential thật vào báo cáo.

Người bảo trì sẽ xác nhận đã nhận báo cáo, đánh giá mức độ và thông báo khi có bản sửa.

## Phạm vi

Trong phạm vi: `vela-server`, Admin API, Vela Studio, Inference API, các endpoint MCP, WebSocket Voice Protocol V1, cấu hình Docker mẫu.

Ngoài phạm vi: lỗi nằm ở dịch vụ provider bên thứ ba, cấu hình triển khai tự đặt sai (ví dụ để `auth.token` rỗng ra Internet), và firmware tham chiếu khi chạy trên phần cứng không kiểm soát.

## Mô hình bảo mật cần biết

- Ba bí mật độc lập, không dùng chung: `auth.token` (voice), `api.jwt_secret` (Admin Web Token, tối thiểu 32 ký tự), khóa JWT của System MCP.
- Admin Password mặc định `admin` bắt buộc đổi ở lần đăng nhập đầu. Đặt lại ngay khi triển khai.
- Credential provider/MCP lưu trong SQLite được mã hóa AES-256-GCM; khóa nằm ngoài database (`[deployment].credential_keys_file` hoặc biến `VOICE_CREDENTIAL_KEY_*`). Mất khóa thì credential không dùng được; lộ khóa cùng database thì credential bị lộ.
- Mọi kết nối voice phải qua admission bằng database. Virtual Device của Studio Assistant dùng ticket một lần (hết hạn sau 30 giây) và Origin tin cậy.
- Speaker recognition chỉ để cá nhân hóa, không dùng để xác thực hay cấp quyền.
- External MCP không theo redirect; hạn chế đích bằng `mcp.external.network.allowed_hosts`.
- SQLite V1 chỉ hỗ trợ một process trên filesystem local.
- Query string `authorization`/`ticket` chỉ dành cho trình duyệt; che query trong access log của proxy cho đường `/voice/v1/`.

Không commit `config.toml`, `docker/secrets.env`, `docker/credential-keys.json`, deploy key hay token (đã nằm trong `.gitignore`).

Chi tiết: [ADR 0051](docs/adr/0051-separate-authenticated-admin-api.md), [ADR 0083](docs/adr/0083-admin-managed-resource-credentials.md), [ADR 0056](docs/adr/0056-external-mcp-outbound-network-policy.md), [cấu hình](docs/reference/configuration.md).
