# Web Crawl

Status: ready-for-human (tickets 02–10 resolved; ticket 01 and tickets 12–13 require human work; ticket 11 is blocked by browser-module prerequisites).

Thiết kế: [docs/web-crawl-design.md](../../docs/web-crawl-design.md). Liên quan: [docs/chromium-browser-module-implementation-guide.md](../../docs/chromium-browser-module-implementation-guide.md) (module `browser`, chưa triển khai). Baseline: `ac6859fb`.

## Mục tiêu

Crawl nhiều trang theo lịch cho từng site được khai báo bằng Crawl Flow, kể cả site cần đăng nhập, và đưa các trang mới hoặc đổi nội dung vào wiki `sources/crawl/<flow>/` để Auto-Flow ingest. Engine crawl là crate thuần `crates/web-crawl`; lịch, đăng nhập, lưu trữ và ghi wiki nằm ở `vela-server`. Render JavaScript đi qua module `browser`, với obscura là engine duy nhất. Đăng nhập bằng import cookie, header hoặc form; không có đăng nhập tương tác.

## Không thuộc mục tiêu

- Stealth, che giấu automation, vượt captcha.
- Resume giữa chừng một lần chạy sau restart.
- Crawl song song nhiều host trong một lần chạy.
- Xoá trang khỏi wiki khi trang gốc biến mất.
- Kịch bản thao tác tự do ngoài bước login.
- Link obscura vào server như thư viện.
- Đăng nhập tương tác (cửa sổ trình duyệt), Chromium.

## Invariant phải giữ

Định nghĩa đầy đủ ở mục 4.2 và mục 10 của tài liệu thiết kế.

- **C1** `web_crawl::crawl` không ghi ra ngoài; trạng thái chỉ đi qua `known` và `report.known`.
- **C2** `crawl` dừng ngay ở `AuthRequired`, không retry.
- **C3** `report.changed` chỉ chứa trang mới hoặc đổi hash.
- **C4** Engine chỉ gọi fetcher cho URL trong scope, không khớp exclude, được robots cho phép, và cách lần trước tới cùng host ít nhất `min_host_delay`.
- **S1** Cookie và header auth chỉ tới `allowed_hosts`, ở mọi bước redirect.
- **S2** Role `Crawl` không mang cookie; flow có auth dùng role `SiteAuth`.
- **S3** Mỗi flow một browser context riêng.
- **S4** Bí mật chỉ lưu dạng mã hoá; không xuất hiện trong log, `Debug`, lỗi, Admin API.
- **S5** Crawler chỉ gửi GET, trừ bước login của strategy `form`.
- **S6** `exclude` mặc định luôn áp dụng.
- **S7** Mỗi lần chạy thử đăng nhập lại tối đa một lần.
- **S8** `HttpFetcher` từ chối IP private, loopback, link-local ở mọi bước redirect.

## Tickets

| # | Ticket | Đợt | Phụ thuộc | Triage |
|---|---|---|---|---|
| 01 | [PoC obscura qua CDP](issues/01-obscura-cdp-poc.md) | A | — | ready-for-human |
| 02 | [Crate `web-crawl`: lõi frontier và scope](issues/02-web-crawl-core.md) | B | — | resolved |
| 03 | [robots.txt và politeness theo host](issues/03-robots-politeness.md) | B | 02 | resolved |
| 04 | [Phát hiện thay đổi và `KnownPages`](issues/04-change-detection.md) | B | 02 | resolved |
| 05 | [`HttpFetcher`](issues/05-http-fetcher.md) | B | 02, 04 | resolved |
| 06 | [`AuthRequired` và `RenderPolicy`](issues/06-auth-required-render-policy.md) | B | 02 | resolved |
| 07 | [Crawl Flow: kiểu dữ liệu, TOML, migration](issues/07-crawl-flow-definition.md) | C | 02 | resolved |
| 08 | [`CrawlService`, ghi wiki, Admin API](issues/08-crawl-service-publish.md) | C | 03, 04, 05, 06, 07 | resolved |
| 09 | [Scheduler cron](issues/09-scheduler.md) | C | 08 | resolved |
| 10 | [`site_auth`: import cookie, `needs_login`](issues/10-site-auth-captured-cookies.md) | D | 08 | resolved |
| 11 | [`RenderedFetcher` trên role `Crawl`/`SiteAuth`](issues/11-rendered-fetcher-site-auth-role.md) | E | 01, 10, browser-module 07, 13 | ready-for-agent (bị chặn) |
| 12 | [Strategy `form`](issues/12-form-login.md) | E | 11, browser-module 13 | ready-for-human |
| 13 | [Admin Web cho Crawl Flow](issues/13-admin-web.md) | F | 08, 10 | ready-for-human |

Đợt B có thể làm song song sau ticket 02. Ticket 01 chạy song song với B–D. Ticket 11 và 12 phụ thuộc tracker [`.scratch/browser-module/`](../browser-module/spec.md).

Sau đợt D, crawl theo lịch có đăng nhập đã chạy được chỉ bằng HTTP (cookie import hoặc header).

## Gate chung cho mọi ticket code

- Test chạy qua `scripts/agent-test.sh`: `targeted <filter> <crate>` trước, sau đó `package <crate>`, cuối cùng `full` trước khi resolve.
- Không chạy `cargo test` trực tiếp, không in toàn bộ log.
- Test viết qua Interface công khai của module (với crate: `crawl()` + fake `PageFetcher`; với server: `CrawlService`, Admin HTTP, file trong `sources/`).
- Không test nào gọi mạng thật. HTTP dùng server cục bộ trong test; browser dùng fake `Browser`.
- Bằng chứng ghi dưới `## Comments` của ticket: commit, gate đã chạy, thời gian.

## Comments

**2026-11-25 — review spec với code tại `3df3fbc5`.** Sửa trong tài liệu thiết kế và ticket:

- Mất trang khi thử lại: `report.known` của lần đầu đã có hash mới nên lần hai coi các trang đó là `unchanged`; mục 8 bước 7 và ticket 10 ghi `changed` của cả hai lần thử.
- robots.txt là `text/plain` mà `HttpFetcher` chỉ nhận HTML: thêm `FetchKind::Robots`, robots luôn đi qua `http`, `AuthCheck` không áp cho robots (03, 05).
- `Body` chỉ 2xx, status khác là `Http(code)`; `AuthCheck` áp cho `Http(code)` (05, 06).
- Hash trên cả HTML dao động vì CSRF token, nonce, bản render; đổi sang text nhìn thấy trong vùng `content_selector`, dùng chung với `WhenEmpty` và `publish` (04, 06, 08).
- `header` + `when_empty`: trang render không có header → `AuthRequired` giả. `header` chỉ đi với `render = "never"` (07).
- `captured_cookies` không có `login_url` nên site trả 200 kèm trang login sẽ không bị phát hiện; thêm `login_url` tuỳ chọn và bắt buộc có `login_url` hoặc `not_redirect_to` (07).
- Không có kho Resource Credential theo tên như TOML giả định: credential seal vào `crawl_flows.credential` với scope `crawl_flow:<id>`; `valid_input` không nhận khoảng trắng nên giá trị nhiều trường và cookie jar base64 trước khi seal; `crawl_sessions` lưu một cột `sealed_jar` (07, 08, 10, 12). Thêm field `header`/`scheme` cho `kind = header`.
- Cờ tắt chặn IP bằng `#[cfg(test)]` không dùng được từ test của `vela-server`; đổi sang feature `test-util` (05, 08).
- `builtin-skills` nhúng bằng `include_str!`, không nạp từ đĩa; built-in Crawl Flow theo cùng mẫu (07).
- `cron`, `chrono-tz` chỉ có trong `Cargo.lock` qua `orchestrator-flow`; ticket 07 thêm vào `Cargo.toml`. `last_run_started_at` không có cột nào; scheduler tính từ `crawl_runs.queued_at` hoặc `crawl_flows.enabled_at` (07, 09).
- `POST .../run` cho flow đang chờ/chạy trả `409`; run có `status`, run sót sau restart → `interrupted` (08).
- File tạm khi ghi atomic bắt đầu bằng `.` để `sources_watch` bỏ qua (08).
- `CredentialMissing` ghi `needs_credential`, không phải `needs_login` (mục 8).
- S8 chặn IP private nên crawl không tới được site trong LAN; ghi rõ là hạn chế chấp nhận.

**2026-11-26 — implementation gates.** Tickets 02–10 are resolved on integration feat/web-crawl through 71959cb1. Final scripts/agent-test.sh full: PASS (688s). Tickets 01, 12 and 13 remain ready-for-human; ticket 11 remains blocked on ticket 01 and browser-module tickets 07/13.
