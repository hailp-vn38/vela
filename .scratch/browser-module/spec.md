# Browser Module

Status: ready-for-human (01, 07, 08, 09, 10, 13 còn gate live/homelab; 04, 12, 14 là wontfix sau quyết định chỉ dùng obscura).

Thiết kế: [docs/chromium-browser-module-implementation-guide.md](../../docs/chromium-browser-module-implementation-guide.md), gồm mục 14 bổ sung 2026-11-25 (**mục 14 thắng** khi khác các mục trước). Caller mới: [docs/web-crawl-design.md](../../docs/web-crawl-design.md), tracker [`.scratch/web-crawl/`](../web-crawl/spec.md). Baseline: `ac6859fb`.

## Mục tiêu

Gom mọi điều khiển browser về một module `crate::browser` với interface `Browser`/`BrowserSession`, một runtime duy nhất cho cả process, ba role cô lập (`Crawl`, `Trusted`, `SiteAuth`). Engine duy nhất là obscura, chạy trong container riêng (cả production lẫn máy dev), server nối qua CDP bằng `ConnectedBrowser`. Muse chuyển sang module này, bỏ `muse/cdp/`, và chỉ đăng nhập bằng import cookie. Cung cấp `fetch_rendered` cho tool agent và những gì crawl theo lịch cần.

## Không thuộc mục tiêu

- Screenshot, PDF, nhiều tab trong một session.
- Che giấu automation, vượt captcha.
- Cho plugin hay caller ngoài module truy cập CDP thô.
- Chromium, role `Interactive`, `LaunchedBrowser`, đăng nhập tương tác.
- Adapter riêng theo tên engine; lệch chuẩn CDP xử lý bằng dò khả năng (mục 14.6).

## Invariant phải giữ

Định nghĩa ở mục 5.1 và 14.5 của tài liệu thiết kế.

- **R1** Toàn process chỉ có một `BrowserRuntime`; không caller nào tự tạo engine hay spawn browser.
- **R2** Một session là một browser context cô lập và một page; `close()` idempotent; `Drop` dọn best-effort.
- **R3** Session giữ một suất `max_sessions` tới khi đóng; hết chỗ sau `acquire_timeout` → `Busy`.
- **R4** Mọi thao tác có timeout.
- **R5** `Crawl` từ chối cookie.
- **R6** Giá trị cookie, tham số `call_function` và giá trị trả về của `evaluate_json`/`call_function` (Muse đọc token qua đây) không xuất hiện trong log, `Debug`, lỗi.
- **R7** Không có thao tác nào lộ CDP thô ra ngoài module.
- **R8** Role chưa cấu hình → `Unavailable`; không nhánh `#[cfg(test)]` trong constructor production.
- **B1–B5** Invariant của role `SiteAuth` (mục 14.5).
- **K1** Container browser thoả sáu điều kiện ở mục 14.4.

## Tickets

| # | Ticket | Phase | Phụ thuộc | Triage |
|---|---|---|---|---|
| 01 | [PoC obscura trên homelab](issues/01-homelab-poc.md) | 0 | — | ready-for-human |
| 02 | [Interface, `BrowserRuntime`, fake](issues/02-interface-runtime-fake.md) | 1 | — | resolved |
| 03 | [`cdp.rs`: internal seam và sự kiện](issues/03-cdp-internal-seam.md) | 1 | 02 | resolved |
| 04 | [`LaunchedBrowser`](issues/04-launched-browser.md) | — | — | wontfix |
| 05 | [Chuyển Muse sang `browser::shared()`](issues/05-migrate-muse.md) | 1 | 07 | resolved |
| 06 | [`WaitUntil`, `PageLoad`, sửa bootstrap Muse](issues/06-wait-until-page-load.md) | 2 | 05 | resolved |
| 07 | [`ConnectedBrowser`, config, lifecycle](issues/07-connected-browser.md) | 1 | 03 | ready-for-human |
| 08 | [Image obscura, compose, firewall](issues/08-docker-compose-firewall.md) | 2 | 01, 07 | ready-for-human |
| 09 | [Test với endpoint thật](issues/09-real-browser-tests.md) | 2 | 06, 08 | ready-for-human |
| 10 | [`fetch_rendered` và tool `fetch_rendered_html`](issues/10-fetch-rendered-tool.md) | 3 | 06, 07 | ready-for-human |
| 11 | [Gỡ `cdp_port`/`headless` bước 1](issues/11-remove-cdp-port-headless.md) | 4 | 05 | resolved |
| 12 | [Huỷ login bỏ dở, UI theo `availability`](issues/12-abandon-login-availability-ui.md) | — | — | wontfix |
| 13 | [Role `SiteAuth` và interface cho crawl](issues/13-site-auth-role.md) | 5 | 06, 07 | ready-for-human |
| 14 | [Image obscura cho `Crawl`/`SiteAuth`](issues/14-obscura-image.md) | — | — | wontfix (gộp vào 08) |

Thứ tự: 02 → 03 → 07 → 05 → 06. Sau đó 10, 11, 13 độc lập nhau. Ticket 01 không sửa Rust, chạy song song với 02–07, nhưng phải đạt trước 08. Máy dev cần một obscura đang chạy (Docker hoặc binary) từ ticket 07 trở đi để thử tay; test tự động vẫn dùng fake.

Ticket web-crawl 11 cần ticket 07 và 13 của tracker này; web-crawl 12 cần ticket 13.

## Gate chung cho mọi ticket code

- Test chạy qua `scripts/agent-test.sh`: `targeted <filter> vela-server` trước, `package vela-server`, cuối cùng `full` trước khi resolve.
- Không chạy `cargo test` trực tiếp, không in toàn bộ log.
- Test qua interface `Browser`/`BrowserSession`; caller test bằng fake. Test thay thế test cũ gắn với `context_key`/`dispose_context`, không xếp chồng.
- Test với browser thật chỉ chạy khi đặt `BROWSER_TEST_ENDPOINT` (obscura); đã đặt mà endpoint lỗi thì test fail, không skip.
- Số dòng trong tài liệu thiết kế đã lệch; tìm lại bằng grep.
- Bằng chứng ghi dưới `## Comments`: commit, gate đã chạy, thời gian.

## Comments

**2026-11-25 — review spec với code tại `ac6859fb`.** Sửa trong ticket và tài liệu thiết kế:

- Không có fake browser nào trong repo (`services/llm_gateway/tests.rs` không có); test Muse đi nhánh `#[cfg(test)]` trả `None`, nên tier 3 chưa có test. Ticket 02 tạo fake mới, ticket 05 viết test tier 3 mới thay vì "giữ kịch bản".
- `SharedGatewayHub::global()` không tồn tại; mẫu global dùng `OnceLock` như `SystemLogHub::global()`. `init` phải chịu được việc gọi nhiều lần vì test dựng app qua `app::Startup` nhiều lần trong một process.
- `browser::init`/`shutdown` chuyển từ ticket 05 sang ticket 07 (đúng tên ticket "lifecycle"); lỗi 7 xong ở 07.
- `cookies()` dùng dạng cuối `Vec<BrowserCookie>` ngay từ ticket 02 để Muse không phải chuyển hai lần; `CookieParam` chuyển vào `browser` ở ticket 02 để module không import Muse.
- Ticket 03 ghi rõ hành vi `navigate` trước ticket 06.
- Ticket 05 giới hạn việc xoá `cfg(test)` vào nhánh chọn browser; `verify_online: !cfg!(test)` ngoài phạm vi.
- Ticket 10: `WorkspaceToolKit::html_workspace` là field public ở `orchestrator-flow` 0.6.1, không cần sửa thư viện.
- Ticket 11: Admin UI render từ `descriptor.rs`; thêm `effective_*` và điều kiện validate `cdp_port >= 1024`; đường dẫn `hub/pools.rs`, `provider/mod.rs`.
- Ticket 08: config production nằm ở `docker/config.prod.toml`, `docker/config.prod.example.toml`.
- Ticket 09: mất kết nối giả lập bằng TCP proxy trong test.
- Ticket 13: dùng chung một handler `Fetch` với chặn resource của ticket 06.
- R6 mở rộng cho giá trị trả về của `evaluate_json`/`call_function`.

**2026-11-25 — review và đồng bộ trạng thái.** Candidate commit `e1bb4a78` bổ sung harness browser thật và đóng session ngay khi SiteAuth phát hiện điều hướng ngoài policy. Review Standards/Spec không còn finding. `targeted browser`, `package vela-server` (exit 0/1785s) và `full` (exit 0/2195s) PASS. `BROWSER_TEST_ENDPOINT` chưa được đặt; acceptance obscura/homelab của 01, 07, 08, 09, 10, 13 vẫn pending.

**2026-11-26 — review code nhánh và sửa.** Chưa commit; tính trên `691391b0`.

- `ConnectedBrowser`: WebSocket handshake CDP chưa có timeout. Endpoint nhận TCP mà không trả lời sẽ treo `open_session` mãi, giữ luôn mutex kết nối (vi phạm R4). Đã bọc trong `DISCOVERY_TIMEOUT`. Test `connected_browser_times_out_when_websocket_handshake_hangs` fail khi chưa có fix.
- `CdpBrowserSession::navigate` nhận cả `Page.navigatedWithinDocument` do trang tự phát (pushState, hoặc sự kiện còn đọng từ trang trước), nên điều hướng sang tài liệu khác có thể trả về trước khi trang mới load. Giờ sự kiện này chỉ được tính khi `Page.navigate` không trả `loaderId` (điều hướng cùng tài liệu). Sự kiện đọng cũng được xả trước `Page.navigate`. Test `browser_session_cross_document_navigation_ignores_same_document_events` fail khi chưa có fix.
- `dispatch_events` dùng `try_send` cho kênh sự kiện điều hướng. Trước đây session rảnh mà buffer 256 đầy thì `send().await` làm kẹt xử lý `Fetch.requestPaused` và kiểm tra host của SiteAuth.
- Đã dọn lỗi clippy `-D warnings` của nhánh: biến thể `CdpError::JsException` không bao giờ được tạo, helper chỉ dùng trong test (`open`, `subscribe_events_with_capacity`, `dropped_events`) giờ có `#[cfg(test)]`, xoá import thừa, harness dùng chung có `allow(dead_code)`, guard mutex giữ qua `await` trong test.
- Gate: `targeted browser` PASS (229s), `package vela-server` PASS (529s), `full` PASS (687s), `clippy -p vela-server --all-targets -D warnings` PASS. `BROWSER_TEST_ENDPOINT` vẫn chưa được đặt.
