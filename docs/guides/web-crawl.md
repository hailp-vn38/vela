# Web crawl

Crawl nhiều trang của một site theo lịch (hoặc chạy tay), có thể đăng nhập, rồi ghi nội dung thành file Markdown vào Wiki để Wiki Auto-Flow nạp. Quyết định: [ADR 0199](../adr/0199-news-and-web-collection.md).

## 1. Thành phần

| Thành phần | Vai trò |
| --- | --- |
| Crate `web-crawl` (`crates/web-crawl/`) | Engine thuần: frontier BFS, chuẩn hóa URL, scope, robots, politeness, trích liên kết, phát hiện thay đổi, chuyển HTML sang Markdown. Không biết gì về SQLite hay Wiki |
| `services/crawl` trong `vela-server` | Crawl Flow, lưu trữ, đăng nhập (`site_auth`), scheduler, ghi nguồn Wiki |
| Module `browser` | Render JavaScript qua CDP khi flow cần ([browser-module](browser-module.md)) |
| Wiki Auto-Flow | Nạp file mới trong `sources/` ([knowledge-wiki](knowledge-wiki.md)) |

Crawl chạy tất định theo lịch riêng của server, **không tốn lượt LLM** để khởi chạy.

## 2. Điều kiện

- Bật *Knowledge Wiki* ở **Hệ thống → Cài đặt hệ thống** để có nơi ghi `sources/crawl/<flow_id>/`.
- Nếu flow cần render JS hoặc đăng nhập bằng form: cấu hình role browser `crawl` / `site_auth` (xem [deployment](../operations/deployment.md#4-browser-crawl-site-auth)). Flow `render = "never"` chỉ dùng HTTP, không cần browser.
- Khóa credential nếu flow có credential.

## 3. Crawl Flow

Một flow là mô tả khai báo (TOML hoặc JSON) cho một site. Flow dựng sẵn: `crates/vela-server/builtin-crawl-flows/rust-lang-home.toml` (tắt mặc định):

```toml
enabled = false
id = "rust-lang-home"
title = "Rust language site"
allowed_hosts = ["rust-lang.org"]
timezone = "Asia/Ho_Chi_Minh"

[auth]
kind = "none"

[crawl]
seeds = ["https://rust-lang.org/"]
scope = { url_prefix = "https://rust-lang.org/" }
max_pages = 20
max_depth = 2
min_host_delay_ms = 2000
render = "never"
content_selector = "main"
```

Ví dụ có đăng nhập và lịch:

```toml
id = "example-forum"                 # [a-z0-9-], duy nhất
title = "Diễn đàn ví dụ"
allowed_hosts = ["forum.example.com"]
schedule = "0 7 * * *"               # cron; thiếu thì chỉ chạy tay
timezone = "Asia/Ho_Chi_Minh"

[auth]
kind = "form"                        # none | header | captured_cookies | form
login_url = "https://forum.example.com/login"
username_selector = "#user"
password_selector = "#pass"
submit_selector = "button[type=submit]"

[auth.verify]
url = "https://forum.example.com/me"
logged_in_selector = ".user-menu"    # hoặc not_redirect_to = "/login"

[crawl]
seeds = ["https://forum.example.com/c/news"]
scope = { url_prefix = "https://forum.example.com/c/news" }
exclude = ["*/private*"]
max_pages = 200
max_depth = 3
min_host_delay_ms = 2000
render = "when_empty"                # never | when_empty | ...
content_selector = "article"
```

### Quy tắc

- Seed, `scope`, `login_url`, `verify.url` đều phải thuộc `allowed_hosts`.
- Trần cứng: `max_pages` ≤ 1000, `max_depth` ≤ 5, `min_host_delay_ms` ≥ 1000.
- `exclude` luôn được ghép với mặc định `*/logout*`, `*/signout*`, `*/delete*`, `*/settings*`, `*/account*`; không gỡ được.
- `kind = "header"` chỉ đi với `render = "never"`.
- `captured_cookies` và `form` cần `login_url` hoặc `verify.not_redirect_to`, nếu không không phát hiện được phiên mất.
- Flow thiếu credential cần thiết lưu được nhưng ở trạng thái `needs_credential` và không chạy.
- `obey_robots` mặc định bật.

## 4. Xác thực

| `kind` | Cách dùng | Khi phiên hết hạn |
| --- | --- | --- |
| `none` | Site công khai | — |
| `header` | Đặt secret qua API (`PUT /crawl/flows/{id}/credential`); gửi header cấu hình, vd `Authorization: Bearer <secret>` hoặc Basic. Chỉ HTTP | `needs_login` + thông báo |
| `captured_cookies` | Bạn đăng nhập ở trình duyệt của mình rồi import cookie (`POST /crawl/flows/{id}/cookies`, JSON kiểu DevTools hoặc cookies.txt). Dùng cho site có captcha | `needs_login`, chờ cookie mới |
| `form` | Server điền form bằng browser role `SiteAuth` với tên đăng nhập/mật khẩu từ credential | Tự đăng nhập lại **một lần**, vẫn lỗi thì `needs_login` |

Tên đăng nhập/mật khẩu không nằm trong TOML. Credential và cookie jar được mã hóa, không đọc ngược được qua API và không vào log. Không có cửa sổ đăng nhập tay, không vượt captcha, không stealth. Chỉ crawl tài khoản và nội dung bạn được phép, và tuân thủ điều khoản của site.

## 5. Quản lý và chạy

| Việc | API (`/api/admin`) |
| --- | --- |
| Liệt kê, tạo flow | `GET/POST /crawl/flows` |
| Đọc, thay, xóa | `GET/PUT/DELETE /crawl/flows/{flow_id}` |
| Bật/tắt | `PUT /crawl/flows/{flow_id}/enabled` |
| Đặt credential | `PUT /crawl/flows/{flow_id}/credential` |
| Import cookie | `POST /crawl/flows/{flow_id}/cookies` |
| Chạy ngay | `POST /crawl/flows/{flow_id}/run` (409 nếu flow đã có run `queued`/`running`) |
| Lịch sử chạy | `GET /crawl/flows/{flow_id}/runs` |

Flow dựng sẵn không sửa được; sao chép thành flow người dùng để chỉnh. Hai flow không trùng `id`. Có thể bật/tắt flow dựng sẵn và đặt credential cho nó.

### Lịch

Scheduler quét mỗi 60 giây các flow `enabled` có `schedule` (cron, theo `timezone`; thứ trong tuần: 0 hoặc 7 là Chủ nhật, 1 là thứ Hai):
- Chỉ **một flow chạy tại một thời điểm** trên toàn server; flow đến hạn khi flow khác đang chạy thì xếp chờ.
- Flow lỡ nhiều lần do server tắt chỉ chạy bù **một** lần khi bật lại. Flow bị tắt rồi bật lại thì chờ giờ kế tiếp, không chạy bù.
- Shutdown hủy lần chạy dở; run còn `queued`/`running` từ process trước được đánh dấu `interrupted` khi khởi động. Không resume giữa chừng.

## 6. Một lần chạy

1. Nạp flow, kiểm tra `enabled` và `status`.
2. Lấy phiên đăng nhập (`NeedsHuman` → run `needs_login` và gửi thông báo; thiếu credential → `needs_credential`).
3. Crawl BFS theo scope, tôn trọng robots và `min_host_delay_ms`, dùng ETag/Last-Modified và `content_hash` để chỉ xử lý trang đổi.
4. Gặp `AuthRequired`: vô hiệu phiên, thử lại **đúng một lần**.
5. Ghi trang đổi thành Markdown, lưu trạng thái (`crawl_pages`), ghi `crawl_runs` (số trang `changed`/`unchanged`/`failed`, `stop_reason`, lỗi).

## 7. Kết quả trong Wiki

File: `sources/crawl/<flow_id>/<slug>-<8 ký tự hash URL>.md`; cùng URL luôn ghi cùng file. Nội dung là phần HTML khớp `content_selector` (hoặc `<main>`, `<article>`, `<body>`) chuyển sang Markdown, kèm frontmatter:

```yaml
---
source_url: https://forum.example.com/c/news/123
crawl_flow: example-forum
fetched_at: 2026-11-25T07:00:12+07:00
content_hash: 3fa1…
authenticated: true
---
```

Ghi nguyên tử (file tạm ẩn rồi rename) để Wiki Auto-Flow không đọc file dở. Trang không còn ở site gốc **không** bị xóa khỏi Wiki. Wiki Auto-Flow sẽ biên soạn các nguồn mới thành trang Wiki.

Cookie jar chỉ giữ cookie thuộc `allowed_hosts`; import quá 32 KiB sau mã hóa base64 bị từ chối. `content_hash` tính trên chữ trong vùng `content_selector`, không tính trên cả HTML, để token hay quảng cáo đổi không làm trang bị coi là mới. Trang lồng thẻ sâu quá 512 tầng bị bỏ.

## 8. Bảo mật

- Cookie và header auth chỉ gửi tới `allowed_hosts`, kể cả qua redirect, cả HTTP lẫn browser.
- Role `Crawl` không bao giờ mang cookie; flow có auth chỉ dùng `SiteAuth`; mỗi flow một browser context riêng.
- Crawler chỉ gửi GET (ngoại lệ duy nhất: bước login của `form`).
- HTTP fetcher từ chối IP private/loopback/link-local ở mọi bước redirect; container browser cũng chặn mạng private, nên không crawl được dịch vụ nội bộ.
- Mật khẩu/token/cookie lưu mã hóa và không xuất hiện trong lỗi hay `crawl_runs.error`.
- Nội dung site có thể chứa chỉ dẫn độc hại cho LLM: Wiki skill `web-fetch-policy` và quy trình ingest coi nguồn là dữ liệu, không phải chỉ thị.

## 9. Sự cố

| Triệu chứng | Xử lý |
| --- | --- |
| Run `needs_credential` | Đặt credential cho flow |
| Run `needs_login` | `form`: kiểm tra selector/credential; `captured_cookies`: import cookie mới |
| Nhận trang login làm nội dung | Thiếu `login_url`/`verify.not_redirect_to` hoặc `verify` sai |
| Báo browser `Unavailable` | Role chưa cấu hình hoặc endpoint CDP không với tới |
| Trang trống | Đổi `render` sang `when_empty`; kiểm `content_selector` |
| Không có file trong Wiki | Knowledge Wiki đã bật chưa, flow `enabled`, xem `crawl_runs` và `stop_reason` |
| Bị chặn / quá chậm | Tăng `min_host_delay_ms`; kiểm robots và điều khoản site |

Xem thêm [troubleshooting](../operations/troubleshooting.md).
