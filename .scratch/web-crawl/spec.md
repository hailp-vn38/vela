# Web Crawl

Status: ready-for-agent (ticket 01 và 12–13 là ready-for-human hoặc bị chặn; xem bảng).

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
| 02 | [Crate `web-crawl`: lõi frontier và scope](issues/02-web-crawl-core.md) | B | — | ready-for-agent |
| 03 | [robots.txt và politeness theo host](issues/03-robots-politeness.md) | B | 02 | ready-for-agent |
| 04 | [Phát hiện thay đổi và `KnownPages`](issues/04-change-detection.md) | B | 02 | ready-for-agent |
| 05 | [`HttpFetcher`](issues/05-http-fetcher.md) | B | 02, 04 | ready-for-agent |
| 06 | [`AuthRequired` và `RenderPolicy`](issues/06-auth-required-render-policy.md) | B | 02 | ready-for-agent |
| 07 | [Crawl Flow: kiểu dữ liệu, TOML, migration](issues/07-crawl-flow-definition.md) | C | 02 | ready-for-agent |
| 08 | [`CrawlService`, ghi wiki, Admin API](issues/08-crawl-service-publish.md) | C | 03, 04, 05, 06, 07 | ready-for-agent |
| 09 | [Scheduler cron](issues/09-scheduler.md) | C | 08 | ready-for-agent |
| 10 | [`site_auth`: import cookie, `needs_login`](issues/10-site-auth-captured-cookies.md) | D | 08 | ready-for-agent |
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
