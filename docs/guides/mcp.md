# MCP trong Vela

Vela dùng Model Context Protocol theo **bốn cách khác nhau**, mỗi cách có quyền hạn và cấu hình riêng. Đừng nhầm lẫn: chúng là bốn quyền hạn độc lập.

| Loại | Ai là server | Ai là client | Dùng để |
| --- | --- | --- | --- |
| **Device MCP** | Thiết bị (firmware) | Vela server | Cho agent điều khiển phần cứng (âm lượng, đèn...) trong phiên voice |
| **External MCP** | Dịch vụ MCP bên ngoài (Streamable HTTP) | Vela server | Cho agent dùng công cụ bên ngoài (thời tiết, nhà thông minh...) |
| **System MCP** | Vela server | Studio Assistant (và HTTP JWT tùy chọn) | Quản trị chỉ đọc + đề xuất thay đổi |
| **Knowledge MCP** | Vela server (`/mcp/knowledge`) | Agent bên ngoài (Claude, Cursor...) | Đọc/ghi Knowledge Wiki |

## 1. Device MCP

Thiết bị khai báo `features.mcp = true` trong `hello`, rồi server chạy khám phá trên chính socket đó ([Flow 07](../flows/07-device-mcp.md)): `initialize` → `tools/list` (có phân trang `nextCursor`) → sẵn sàng. Payload bọc trong message `{"type":"mcp","session_id","payload":{jsonrpc…}}` ([protocol](../reference/websocket-protocol-v1.md)). V1 hỗ trợ ba method: `initialize`, `tools/list`, `tools/call`.

- Mọi tool hợp lệ, không mơ hồ từ lần khám phá **đầy đủ** được công bố cho phiên của **chính Device đó**, độc lập với Speaker Policy.
- Khám phá lỗi, từng phần, tên gốc trùng hoặc tên sau làm sạch đụng nhau ⇒ phiên **không có catalog** (không gọi được tool nào).
- Mọi lệnh gọi cần phiên sở hữu, lượt đang hoạt động và tuân giới hạn thực thi ([configuration](../reference/configuration.md#cài-đặt-trên-admin-web)).
- Các endpoint duyệt tool riêng cho Device đã gỡ (`device-tool-allowlist`, `device-tool-recovery` trả 404).

Cấu hình:

```toml
[mcp]
enabled = true
call_timeout_ms = 30000
discovery_timeout_ms = 10000
```

Cách trả kết quả tool đặt ở **Hệ thống → Cài đặt hệ thống** → *Hội thoại*: LLM diễn đạt rồi đọc (mặc định), đọc nguyên kết quả (chỉ text thuần thành công), hoặc không đọc; kèm ngoại lệ theo tên tool gốc, ví dụ `self.audio_speaker.set_volume`. Phiên mới dùng ngay.

## 2. External MCP

Server MCP phía server (Streamable HTTP), gắn vào Agent; snapshot **một lần** lúc admit mỗi phiên.

**Thiết lập:**
1. Studio → MCP: khai báo server (`POST /mcp-servers`) với endpoint, transport, tham chiếu auth. Token lưu mã hóa; thường dùng biến `VOICE_MCP_<TÊN>_TOKEN`.
2. Kiểm tra: `POST /mcp-servers/{key}/test/connection` và `…/test/discover` (hoặc `/mcp-tests/*` cho bản nháp). Kết quả test không tự duyệt tool.
3. Gắn vào Agent: `PUT /agents/{key}/mcp-bindings/{server_key}`.
4. **Duyệt tool**: `GET /agents/{key}/tool-allowlist` liệt kê tool đã quan sát; `PUT` (kèm `If-Match` revision) với `{server_key, original_name, observed_revision, fingerprint, allowed, sensitive}`.

**Quy tắc quyền** ([tool-allowlist](../api/tool-allowlist.md)):
- Mọi Agent **mặc định từ chối** mọi tool External. Khám phá không cấp quyền.
- Tool đánh dấu `sensitive` vẫn bị chặn vì V1 chưa có Independent Confirmation.
- Thêm duyệt chỉ có hiệu lực cho **kết nối mới**. Thu hồi duyệt, đổi cấu hình, tool biến mất hoặc description/schema **thay đổi** (drift) sẽ vô hiệu phiên liên quan bằng đóng WebSocket `1008` và chặn dispatch mới. Khám phá lại hợp đồng cũ không khôi phục duyệt.
- Đổi endpoint/header/auth/enabled đòi duyệt lại; đổi tên hiển thị hay timeout thì giữ duyệt.

**Giới hạn và mạng** (`[mcp.external]`):

| Khóa | Mẫu |
| --- | --- |
| `per_server_resolution_timeout_ms`, `overall_resolution_budget_ms` | 3000, 5000 |
| `max_concurrent_calls_per_server` | 16 (dùng chung mọi phiên) |
| `limits.max_tools_per_server`, `max_tools_per_session` | 128, 512 |
| `limits.max_tool_schema_bytes`, `max_tool_description_bytes`, `max_external_tool_result_bytes` | 16384, 4096, 16384 |
| `limits.max_pages_per_server` | 32 |
| `network.allowed_hosts` | `[]` (rỗng = mọi host; redirect không bao giờ được theo) |

Vượt giới hạn catalog thì **từ chối**, không cắt bớt. Server lỗi chỉ loại các tool của nó khỏi phiên (fail-soft), không đóng phiên ([ADR 0053](../adr/0053-external-mcp-is-fail-soft-in-v1.md)). Metrics: [observability](../operations/observability.md#5-metrics-external-mcp).

## 3. System MCP

Công cụ quản trị chỉ đọc cho **Studio Assistant** (Virtual Device), dùng cùng lõi với route `/mcp/system`. Device vật lý không bao giờ nhận các tool này. Chi tiết: [system-mcp](../api/system-mcp.md).

- Trần triển khai: *System MCP* ở **Hệ thống → Cài đặt hệ thống** (mặc định tắt, đổi thì cần khởi động lại).
- Bốn quyền do Admin cấp, có revision: `system_read`, `mcp_read`, `mcp_discover`, `mcp_manage_request`. Chỉnh trong Studio (System → Studio Assistant → System MCP) hoặc `PUT /system-mcp/grants` (`If-Match`). Hai quyền đọc kế thừa cờ triển khai lần đầu; discover và đề xuất mặc định tắt.
- Tool đọc: `system_get_status`, `system_get_resources`, `mcp_list_servers`, `mcp_get_server`, `mcp_list_tools`, `mcp_get_agent_bindings`. `mcp_discover_tools` cần quyền discover, không bao giờ duyệt hay chạy tool ngoài.
- **Đề xuất thay đổi** (`mcp_request_server_change`, `mcp_request_agent_binding_change`, `mcp_request_tool_review`) chỉ tạo proposal. **Lời đồng ý bằng giọng nói hoặc trường do model sinh không thể xác nhận**: Admin phải `POST /system-mcp/change-requests/{id}/confirm` (hoặc `/reject`) với Admin bearer và Origin tin cậy. Proposal nằm trong RAM, tối đa 256 (16 mỗi caller), sống 5 phút, mất khi restart.
- Thu hồi quyền đóng các phiên bị ảnh hưởng và chặn gọi tiếp.
- **Route HTTP JWT** `/mcp/system` mặc định **không có**. Bật bằng `[system_mcp.http]` cùng khóa riêng `VOICE_SYSTEM_MCP_JWT_KEY` (≥ 32 byte ngẫu nhiên, khác Admin và Voice token). Thu hồi token: `POST /system-mcp/token-revocations`.

## 4. Knowledge MCP

Cho agent ngoài đọc/ghi Wiki ([knowledge-wiki](knowledge-wiki.md#6-dùng-wiki-từ-giọng-nói-và-agent-ngoài)).

```toml
[wiki.mcp]
enabled = true
path = "/mcp/knowledge"
allow_write = true
token = "…"                 # hoặc read_token / write_token
max_concurrency = 16
call_timeout_ms = 30000
max_result_chars = 12000
```

Xác thực `Authorization: Bearer <token>` hoặc `X-API-Key`; **không** dùng Admin token. `read_token` chỉ đọc, `write_token` đọc-ghi; quản lý token qua `/system-mcp/knowledge/tokens`. Biến: `VOICE_WIKI_MCP_ENABLED`, `…_TOKEN`, `…_READ_TOKEN`, `…_WRITE_TOKEN`. Ghi đi qua cổng ghi kiểm soát.

Binary stdio `wiki-mcp` (crate `crates/wiki`, build `cargo build -p wiki --features mcp --bin wiki-mcp`) phục vụ cùng bộ tool cho client cục bộ ([crates/wiki](../../crates/wiki/Cargo.toml)).

## 5. Vision

Khi bật *Vision* ở **Hệ thống → Cài đặt hệ thống**, server mở `/mcp/vision/explain` (ảnh + câu hỏi); `advertise_via_mcp` cho phép quảng bá như tool. Giới hạn `max_image_bytes`, `max_question_bytes`.

## 6. Chọn loại nào

| Mục tiêu | Dùng |
| --- | --- |
| Agent điều khiển loa/đèn của chính thiết bị | Device MCP |
| Agent gọi API/dịch vụ bên ngoài | External MCP |
| Hỏi trợ lý trên Studio về trạng thái hệ thống, đề xuất đổi cấu hình MCP | System MCP |
| Claude Code/Cursor đọc/ghi Wiki | Knowledge MCP |

## 7. Bảo mật tóm tắt

- External: mặc định từ chối, duyệt từng tool theo fingerprint; drift thu hồi và ngắt phiên; `allowed_hosts`; không theo redirect; token mã hóa.
- System: quyền tối thiểu, đề xuất cần xác nhận của Admin, không lộ secret.
- Knowledge: token riêng, tách đọc/ghi.
- Device: chỉ phục vụ phiên của chính thiết bị.
- Xem [security-hardening](../operations/security-hardening.md).

## 8. Sự cố

| Triệu chứng | Xử lý |
| --- | --- |
| Agent không thấy tool External | Chưa duyệt, server lỗi/timeout khám phá, host ngoài `allowed_hosts`, vượt giới hạn catalog |
| Phiên bị đóng `1008` sau khi đổi MCP | Thu hồi/drift: kết nối lại và duyệt lại |
| Device không có tool | Khám phá không đầy đủ hoặc tên trùng; xem log |
| Tool chạy nhưng không đọc kết quả | *Kết quả tool của thiết bị* ở **Hệ thống → Cài đặt hệ thống** |
| System MCP không có tool | *System MCP* đã bật chưa, và quyền chưa cấp; cần reconnect để nhận catalog mới |
| Knowledge MCP 401 | Sai token; đang dùng Admin token |
