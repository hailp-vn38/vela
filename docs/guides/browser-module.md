# Module browser (CDP)

`crate::browser` trong `vela-server` cung cấp trình duyệt headless cho crawl và các tác vụ cần render JavaScript. Server **điều khiển** trình duyệt qua Chrome DevTools Protocol (CDP); trình duyệt chạy ở container riêng, **không** nằm trong image server. Thiết kế gốc: [chromium-browser-module-implementation-guide.md](../chromium-browser-module-implementation-guide.md) (phần bổ sung 2026-11-25, mục 14, thắng khi mâu thuẫn).

## 1. Engine và mô hình

- **Engine duy nhất: Obscura**, chạy như container riêng; không link làm thư viện. Server nói chuyện qua CDP trên network Docker nội bộ.
- Server **chỉ kết nối** tới endpoint do bên ngoài quản lý (`kind = "connect"`); không tự spawn trình duyệt.
- Không có Chromium dự phòng, không có chế độ stealth hay vượt captcha.

## 2. Ba role

Mỗi role là một ranh giới chính sách và một browser process riêng:

| Role | Dùng cho | Cookie | Giới hạn |
| --- | --- | --- | --- |
| `crawl` | Tải trang công khai cần render | **Không bao giờ** mang cookie | `allowed_hosts` không hợp lệ ở role này |
| `site_auth` | Crawl có đăng nhập (form, cookie import) | Có, theo từng flow | Bắt buộc có `allowed_hosts`; cookie ngoài `allowed_hosts` bị từ chối |
| `trusted` | Fallback lấy WebSocket URL của Muse khi Cloudflare chặn HTTP | Chỉ cho mục đích Muse | Chỉ bật khi thực sự cần ([llm-gateway](llm-gateway.md)) |

Cookie của Muse không nằm cùng process với web lạ. Muse **không** đăng nhập bằng trình duyệt: chỉ import cookie.

## 3. Cấu hình

```toml
[browser]
max_sessions = 4
acquire_timeout_secs = 10

[browser.crawl]
kind = "connect"
endpoint = "http://127.0.0.1:9222"

[browser.site_auth]
kind = "connect"
endpoint = "http://127.0.0.1:9223"

[browser.trusted]
kind = "connect"
endpoint = "http://127.0.0.1:9224"
```

Role chưa cấu hình báo `Unavailable` (không lỗi khởi động). `max_sessions` giới hạn số session đồng thời; `acquire_timeout_secs` là thời gian chờ lấy session.

## 4. Chạy browser

**Dev/native:**

```bash
docker compose -f compose.dev-browser.yaml up -d --build
```

Mỗi role một container, chỉ publish ra loopback (9222, 9223, 9224). Container chặn mạng private nên không mở được trang phục vụ từ chính máy.

**Production (`compose.prod.yaml`):** `browser-crawl`, `browser-site-auth` luôn có; `browser-muse` khi `COMPOSE_PROFILES=muse-browser`. Mỗi role có network CDP `internal` riêng chỉ chung với server; không publish cổng.

**Nâng Obscura:** đổi `OBSCURA_VERSION` và hai SHA-256 trong `docker/browser.Dockerfile`, build lại, rồi chạy [test browser thật](../testing/07-browser.md).

Triển khai chi tiết: [deployment](../operations/deployment.md#3-browser-crawl-site-auth).

## 5. Cách phần mềm dùng

Mã nghiệp vụ không cầm CDP trực tiếp; nó gọi lớp `fetch_rendered` / `BrowserSession`:

| Người dùng | Cách dùng |
| --- | --- |
| Tool agent `fetch_rendered_html` | Leo thang khi `fetch_html` trả trang rỗng vì cần JS. Chỉ dùng cho URL nguyên văn; browser `crawl` không khả dụng thì báo lỗi, không lặng lẽ fallback ([skill web-fetch-policy](jobs-and-skills.md#6-skills)) |
| Crawl Flow `render = "when_empty"` | [web-crawl](web-crawl.md) |
| `site_auth` | Điền form đăng nhập, lưu cookie jar mã hóa |
| Muse fallback | Chỉ đọc WebSocket URL của Hatch VM |

`SessionRequest` gồm `role`, `cookies`, `block_resources` (ảnh, media, font) và `allowed_hosts`. `WaitUntil`: `Committed`, `DomContentLoaded`, `Load`. Kết quả tải trang có `http_status` và `final_url`.

## 6. Chính sách bảo mật

- Cookie và header auth chỉ tới `allowed_hosts` của flow, ở mọi bước redirect.
- Mỗi flow một browser context cô lập; cookie giữa các flow không lẫn.
- Chặn tài nguyên ảnh/media/font khi không cần để giảm tải.
- Lớp chặn thật cho mạng private là firewall của container: giữ browser trên network `internal`, không cho truy cập LAN. Trên host Debian dùng quy tắc firewall theo mục 9.3 của thiết kế để chặn dải private và chặn browser chủ động mở kết nối sang server.
- Không dùng `--no-sandbox` khi crawl; nếu không bật được sandbox thì dừng và xem lại phương án.

## 7. Giả định đã nêu trong thiết kế

Các khả năng của Obscura (cô lập cookie theo browser context, `Network.responseReceived`, `Network.setCookies/getCookies`, chặn request ngoài danh sách qua `Fetch`, độ đầy đủ HTML sau render) được kiểm chứng theo [mục 11 của thiết kế crawl](../web-crawl-design.md#11-giả-định-cần-kiểm-chứng); giả định nào sai thì tính năng tương ứng bị thu hẹp (ví dụ chỉ crawl bằng HTTP, hoặc giới hạn một session). Gần đây đã sửa các điểm lạ của CDP trong Obscura và việc gửi session cookie không có `expires`.

## 8. Sự cố

| Triệu chứng | Xử lý |
| --- | --- |
| Role `Unavailable` | Chưa cấu hình `[browser.<role>]` hoặc container không chạy / sai endpoint |
| Hết `max_sessions` | Tăng `max_sessions` hoặc chờ; xem `acquire_timeout_secs` |
| Không mở được trang nội bộ | Có chủ đích: container chặn mạng private |
| Cookie không được gửi | Cookie ngoài `allowed_hosts`, hoặc role `crawl` (không mang cookie) |
| Trang vẫn trống | Site cần hành động tương tác (ngoài phạm vi); thử `render = "never"` + HTTP hoặc cookie import |
| Sau nâng Obscura lỗi | Chạy [test browser thật](../testing/07-browser.md), kiểm `OBSCURA_VERSION` và SHA-256 |
