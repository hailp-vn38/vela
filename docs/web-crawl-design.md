# Crawl nhiều trang theo lịch, có đăng nhập: thiết kế

> **Trạng thái:** thiết kế gốc (2026-11-25); engine và dịch vụ đã triển khai theo [ADR 0162](adr/0162-web-crawl-engine-boundary.md). Hướng dẫn dùng: [guides/web-crawl.md](guides/web-crawl.md). Các giả định về obscura ở mục 11 cần kiểm chứng bằng bộ test browser thật.
>
> **Tracker:** [`.scratch/web-crawl/`](../.scratch/web-crawl/spec.md).
>
> **Mức kiểm chứng:** Khả năng của obscura lấy từ README của dự án, chưa chạy thử. Những gì cần kiểm chứng nằm ở [mục 11](#11-giả-định-cần-kiểm-chứng) và ticket 01.

Thuật ngữ thiết kế (module, interface, seam, adapter, depth, leverage, locality) dùng theo nghĩa của skill `codebase-design`.

## 1. Quyết định

| Câu hỏi | Quyết định |
|---|---|
| Engine crawl đặt ở đâu? | Crate mới `crates/web-crawl`, thuần, không biết gì về vela, wiki hay SQLite |
| Lịch chạy? | Bảng riêng có `cron_expr` cùng một loop trong `vela-server`, không đi qua Schedule của `orchestrator-flow` |
| Kết quả đi đâu? | File Markdown trong `sources/crawl/<flow>/` của wiki; Auto-Flow ingest qua `sources_watch` có sẵn |
| Một site được mô tả thế nào? | **Crawl Flow** khai báo bằng TOML, có một bộ thực thi chung |
| Đăng nhập do ai lo? | Module `services/crawl/site_auth` trong server. Engine chỉ nhận tín hiệu `AuthRequired` |
| Render JavaScript? | Qua module `browser` (đã thiết kế ở [chromium-browser-module-implementation-guide.md](chromium-browser-module-implementation-guide.md), mục 14). Engine duy nhất là obscura, cho cả `Crawl` và `SiteAuth` |
| Link obscura vào làm thư viện? | Không. Chạy như container riêng, nói chuyện qua CDP |
| Có cửa sổ đăng nhập tay không? | Không. `captured_cookies` chỉ lấy cookie bằng import, giống cách Muse đăng nhập |

**Ngoài phạm vi:**
- Che giấu automation, stealth, vượt captcha. Site có captcha thì dùng `captured_cookies`, để người thật đăng nhập.
- Resume giữa chừng một lần chạy sau khi server restart.
- Crawl song song nhiều host trong cùng một lần chạy.
- Xoá trang khỏi wiki khi trang gốc biến mất.
- Kịch bản thao tác tự do (click, cuộn, điền nhiều bước) ngoài bước login.
- Gửi form hay bất kỳ request nào khác GET, ngoại trừ bước login của strategy `form`.

## 2. Bối cảnh

Những gì đã có trong repo:

| Thành phần | Vị trí | Dùng thế nào |
|---|---|---|
| Wiki tự ingest `.md` trong `sources/` | `services/task_flow/sources_watch.rs` | Crawl chỉ cần ghi file; không viết logic ingest |
| Module `browser` với `Browser`/`BrowserSession`, `fetch_rendered` | Đề xuất ở [chromium-browser-module-implementation-guide.md](chromium-browser-module-implementation-guide.md), **chưa triển khai** | Adapter render của crawl đi qua đây |
| Secret Resolver (`seal`/`resolve`), AES-256-GCM | `database/security/secrets.rs`, `database/security/credentials.rs`, [ADR 0083](adr/0083-admin-managed-resource-credentials.md) | Seal mật khẩu, token và cookie jar của Crawl Flow, xem [mục 6.3](#63-lưu-trữ) |
| Notification hub | `services/notification_hub` | Báo Crawl Flow cần đăng nhập lại |
| Schedule cron của `orchestrator-flow` | `types/schedule.rs` (thư viện) | **Không dùng**, xem [mục 7](#7-lịch-chạy) |
| Built-in Job Skill nhúng bằng `include_str!` | `services/task_flow/workspace_seed.rs` | Mẫu nhúng Crawl Flow built-in |

Tài liệu này mở rộng mục 6.3 ("Crawl nhiều trang") của thiết kế module `browser`. Mục 14 của tài liệu đó chốt obscura là engine duy nhất, bỏ role `Interactive`, và thêm role `SiteAuth` ([mục 6.4](#64-role-browser-siteauth)).

## 3. Kiến trúc

```mermaid
flowchart LR
    subgraph server["vela-server"]
        SCH["crawl::scheduler (cron)"] --> SVC["CrawlService::run(flow_id)"]
        ADM["Admin API: chạy ngay"] --> SVC
        SVC --> AUTH["site_auth::SiteSessions"]
        SVC --> FB["fetchers::build"]
        SVC --> PUB["publish → wiki sources/crawl/"]
        FB --> RF["RenderedFetcher"]
        RF --> BR["browser (role Crawl / SiteAuth)"]
        AUTH --> BR
        AUTH --> SEC["Secret Resolver / cookie jar mã hoá"]
    end
    subgraph crate["crates/web-crawl"]
        CR["crawl()"] --> PF["trait PageFetcher"]
        HF["HttpFetcher"] -.implements.-> PF
    end
    SVC --> CR
    RF -.implements.-> PF
    BR -- CDP --> OB["obscura serve (container)"]
    PUB --> SW["sources_watch → Auto-Flow"]
```

Phụ thuộc chỉ đi một chiều: `vela-server → web-crawl`. Module `browser` ở lại server vì Muse cũng dùng nó, nên adapter render nằm ở server và implement trait của crate.

### 3.1. Cấu trúc file

```text
crates/web-crawl/src/
├── lib.rs          Interface: CrawlSpec, crawl(), PageFetcher, CrawlReport, kiểu dữ liệu
├── frontier.rs     Hàng đợi BFS, depth, max_pages, khử trùng URL
├── scope.rs        Chuẩn hoá URL, lọc phạm vi, exclude
├── robots.rs       robots.txt theo host
├── politeness.rs   Khoảng cách tối thiểu giữa hai request tới cùng host
├── change.rs       KnownPages, conditional GET, content hash
├── links.rs        Trích link từ HTML
└── http.rs         HttpFetcher (reqwest): chặn IP private, redirect thủ công, auth theo host

crates/vela-server/src/services/crawl/
├── mod.rs          CrawlService::run(flow_id): điều phối một lần chạy
├── flow.rs         CrawlFlow: kiểu dữ liệu, validate, nạp built-in + DB
├── site_auth/
│   ├── mod.rs      SiteSessions: interface duy nhất ra ngoài
│   ├── login.rs    Thực thi LoginStrategy trên BrowserSession
│   ├── verify.rs   Kiểm tra phiên còn sống
│   └── store.rs    Cookie jar mã hoá trong SQLite
├── fetchers.rs     Dựng HttpFetcher/RenderedFetcher kèm phiên, khoá theo allowed_hosts
├── rendered.rs     Adapter PageFetcher trên browser::BrowserSession
├── scheduler.rs    Cron loop
└── publish.rs      Ghi trang đổi vào wiki sources/crawl/<flow>/

crates/vela-server/builtin-crawl-flows/*.toml   Crawl Flow có sẵn
```

## 4. Crate `web-crawl`

### 4.1. Interface

```rust
pub struct CrawlSpec {
    pub seeds: Vec<Url>,
    pub scope: Scope,
    pub max_pages: usize,
    pub max_depth: u32,
    pub min_host_delay: Duration,
    pub render: RenderPolicy,
    pub auth_check: AuthCheck,
    pub obey_robots: bool,          // mặc định true
    /// Vùng nội dung để tính hash và đếm text; thiếu thì `main` → `article` → `body`.
    pub content_selector: Option<String>,
}

pub enum ScopeRoot { SameHost, UrlPrefix(Url) }

pub struct Scope {
    pub root: ScopeRoot,
    pub exclude: Vec<UrlPattern>,   // glob đơn giản trên URL đã chuẩn hoá
}

pub enum RenderPolicy {
    Never,
    Always,
    /// HTTP trước; render khi text nhìn thấy được ít hơn ngưỡng.
    WhenEmpty { min_text_chars: usize },
}

/// Cách engine nhận ra phiên đã mất, không cần hiểu login.
pub struct AuthCheck {
    pub status_codes: Vec<u16>,               // mặc định [401, 403]
    pub login_urls: Vec<UrlPattern>,          // final URL khớp = đã bị đá ra trang login
}

pub struct FetchRequest {
    pub url: Url,
    pub kind: FetchKind,
    pub validators: Option<Validators>,       // ETag / Last-Modified của lần trước
}

pub enum FetchKind {
    Page,
    /// robots.txt: chỉ gửi qua `http`, nhận `text/plain`.
    Robots,
}

pub enum FetchedPage {
    NotModified { final_url: Url },
    /// Chỉ status 2xx sau redirect; status khác là `FetchError::Http`.
    Body { final_url: Url, status: u16, html: String, validators: Validators },
}

#[async_trait]
pub trait PageFetcher: Send + Sync {
    async fn fetch(&self, req: FetchRequest) -> Result<FetchedPage, FetchError>;
}

pub enum FetchError {
    Blocked(String),     // ngoài phạm vi, IP private, host không được phép
    Timeout,
    TooLarge,
    Network(String),
    Http(u16),           // status không phải 2xx sau redirect
    Unavailable(String), // fetcher render chưa sẵn sàng
}

pub async fn crawl(
    spec: &CrawlSpec,
    known: &KnownPages,
    http: &dyn PageFetcher,
    rendered: Option<&dyn PageFetcher>,
    cancel: CancellationToken,
) -> CrawlReport;

pub struct CrawlReport {
    pub stop: StopReason,
    pub changed: Vec<CrawledPage>,       // chỉ trang mới hoặc đổi nội dung
    pub unchanged: usize,
    pub failed: Vec<(Url, FetchError)>,
    pub known: KnownPages,               // trạng thái mới để lưu lại
    pub seen: Vec<Url>,                  // URL trả body hoặc NotModified trong lần chạy này
}

pub enum StopReason { Completed, MaxPages, Cancelled, AuthRequired { at: Url } }

pub struct CrawledPage { pub url: Url, pub html: String, pub content_hash: [u8; 32] }
```

`KnownPages` ánh xạ URL đã chuẩn hoá sang `(validators, content_hash, links)`. Nó serialize được để server lưu lại. `links` là danh sách link đã thấy ở lần trước, để khi trang trả `NotModified` (không có HTML) engine vẫn đi tiếp được xuống các trang con.

`content_hash` là SHA-256 của text nhìn thấy được (bỏ thẻ, `script`, `style`, `noscript`, chuẩn hoá khoảng trắng) trong vùng `content_selector`, không phải của cả HTML. Hash trên cả HTML đổi ở mỗi lần tải vì CSRF token, nonce, quảng cáo, và bản render của browser càng dao động hơn; khi đó mọi trang đều "đổi" và Auto-Flow ingest lại toàn bộ. `RenderPolicy::WhenEmpty` đếm text trên cùng vùng đó, và `publish` chuyển cùng vùng đó sang Markdown.

### 4.2. Những điều caller phải biết

- `crawl` không ghi gì ra ngoài: không file, không DB, không log nội dung trang. Mọi trạng thái đi vào qua `known` và đi ra qua `report.known`.
- `crawl` không bao giờ panic hay trả `Err`. Lỗi từng trang nằm trong `failed`; lỗi phiên dừng cả lần chạy với `StopReason::AuthRequired`.
- Gặp `AuthRequired` thì engine dừng ngay, không retry, và trả về những trang đã crawl được trước đó. Quyết định đăng nhập lại là việc của caller.
- `changed` chỉ chứa trang có hash khác lần trước. Trang `NotModified` hoặc cùng hash được tính vào `unchanged`.
- Bộ nhớ có giới hạn: tối đa `max_pages` trang, mỗi trang tối đa `max_html_bytes` do fetcher áp.
- Trang có thẻ lồng sâu quá 512 tầng (cùng trần của Chromium) vào `failed` với `Blocked` trước khi parse. Thời gian parse của html5ever tăng theo độ sâu nhân số thẻ, nên trang lồng sâu trong giới hạn `max_html_bytes` vẫn giữ CPU nhiều phút. Engine kiểm tra kết quả của mọi fetcher; `HttpFetcher` cũng tự kiểm tra trang `Page` để bước verify được bảo vệ.
- Engine chỉ gửi GET và chỉ gọi fetcher cho URL nằm trong `scope`, không khớp `exclude`, và được robots cho phép.
- `min_host_delay` áp cho mọi request tới cùng host, kể cả request robots.txt và lần render của `WhenEmpty` sau lần tải HTTP.
- robots.txt luôn đi qua `http` với `FetchKind::Robots`, kể cả khi `RenderPolicy::Always`. `AuthCheck` không áp cho robots.txt.
- `AuthCheck` áp cho `FetchError::Http(code)` với `code` thuộc `status_codes`, và cho `final_url` của `Body`/`NotModified` khớp `login_urls`.
- Khi `rendered` là `None` thì `RenderPolicy::Always` sẽ đưa mọi trang vào `failed` với `Unavailable`, còn `WhenEmpty` giữ kết quả HTTP. `WhenEmpty` không render trang `NotModified`.

### 4.3. Vì sao interface có hình dạng này

| Lựa chọn | Lý do |
|---|---|
| `known` vào, `report.known` ra | Crate không cần storage; test chỉ cần dựng `KnownPages` trong bộ nhớ |
| `PageFetcher` là trait | Seam thật với ba adapter: `HttpFetcher`, `RenderedFetcher`, fake trong test |
| Không có trait cho storage hay sink | Mỗi thứ chỉ có một adapter, nên không tạo seam giả |
| Phát hiện thay đổi trong engine | Không có nó thì mỗi lần chạy theo lịch Auto-Flow sẽ ingest lại toàn bộ |
| `AuthCheck` là dữ liệu | Engine phát hiện mất phiên mà không biết gì về cách đăng nhập |
| `RenderPolicy::WhenEmpty` | Crawl tự động không có agent đứng chọn tool, nên fallback ngầm ở đây hợp lý, khác với tool `fetch_rendered_html` |

**Đánh đổi:** server restart giữa chừng thì lần chạy làm lại từ đầu. Chấp nhận được vì `max_pages` có giới hạn và trang không đổi bị lọc ở bước conditional GET.

### 4.4. `HttpFetcher`

```rust
pub struct HttpFetcherConfig {
    pub timeout: Duration,
    pub max_html_bytes: usize,
    pub user_agent: String,          // định danh thật, không giả trình duyệt
    pub max_redirects: u8,
    pub auth: Option<HttpAuth>,
}

pub struct HttpAuth {
    pub hosts: Vec<String>,                     // = allowed_hosts của Crawl Flow
    pub headers: Vec<(HeaderName, HeaderValue)>, // Cookie hoặc Authorization, set_sensitive(true)
}
```

- Chỉ chấp nhận `http`/`https`, từ chối URL có userinfo.
- Phân giải DNS và từ chối IP private, loopback, link-local trước mỗi kết nối, kể cả ở từng bước redirect. Hệ quả: crawl không tới được site trong LAN; chấp nhận trong phạm vi này.
- `FetchKind::Page` chỉ nhận `text/html`, `application/xhtml+xml`; `FetchKind::Robots` nhận `text/plain`. Loại khác → `Blocked`.
- Test (của crate và của `vela-server`) cần gọi server `127.0.0.1`. Cờ tắt chặn IP chỉ có sau cargo feature `test-util` của `web-crawl`, bật trong `[dev-dependencies]` của `vela-server`. Không dùng `#[cfg(test)]` vì nó không hiện ra với crate khác.
- Tự xử lý redirect thay vì để reqwest tự đi, để kiểm tra từng bước: header auth chỉ gắn khi host của bước đó nằm trong `auth.hosts`.
- `Debug` của `HttpAuth` không in giá trị header.

## 5. Crawl Flow

**Crawl Flow** là mô tả khai báo cho một site: phạm vi crawl, cách đăng nhập, cách kiểm tra phiên, phần nội dung cần lấy và lịch chạy. Mọi flow đi qua cùng một bộ thực thi là `CrawlService::run`.

### 5.1. Định dạng

```toml
id = "example-forum"             # [a-z0-9-], duy nhất, dùng làm thư mục trong sources/crawl/
title = "Diễn đàn ví dụ"
allowed_hosts = ["forum.example.com"]
schedule = "0 7 * * *"           # tuỳ chọn; thiếu thì chỉ chạy tay
timezone = "Asia/Ho_Chi_Minh"

[auth]
kind = "form"                    # none | header | captured_cookies | form
login_url = "https://forum.example.com/login"
username_selector = "#user"
password_selector = "#pass"
submit_selector = "button[type=submit]"
# Tên đăng nhập và mật khẩu không nằm trong TOML: đặt qua Admin API, seal vào crawl_flows.credential (mục 6.3)

[auth.verify]
url = "https://forum.example.com/me"
logged_in_selector = ".user-menu"    # hoặc: not_redirect_to = "/login"

[crawl]
seeds = ["https://forum.example.com/c/news"]
scope = { url_prefix = "https://forum.example.com/c/news" }
exclude = ["*/logout*"]
max_pages = 200
max_depth = 3
min_host_delay_ms = 2000
render = "when_empty"
content_selector = "article"
```

`auth` của hai kiểu còn lại:

```toml
[auth]
kind = "header"
header = "Authorization"         # tên header
scheme = "Bearer"                # tuỳ chọn; giá trị gửi = "<scheme> <secret>"

[auth]
kind = "captured_cookies"
login_url = "https://forum.example.com/login"   # tuỳ chọn, chỉ để nhận ra phiên đã mất
```

`AuthCheck.login_urls` gồm `<login_url>*` (bỏ query) và `*<not_redirect_to>*` nếu có.

### 5.2. Quy tắc validate

- Mọi seed và `scope` phải thuộc `allowed_hosts`. `login_url` và `verify.url` cũng vậy.
- `exclude` luôn được ghép thêm danh sách mặc định: `*/logout*`, `*/signout*`, `*/delete*`, `*/settings*`, `*/account*`.
- `max_pages` ≤ 1000, `max_depth` ≤ 5, `min_host_delay_ms` ≥ 1000. Đây là trần cứng, không cấu hình được.
- `kind = "header"` chỉ đi với `render = "never"`. Header không chuyển sang browser được, nên trang render sẽ không có auth, trả 401 hoặc trang login và làm crawl dừng `AuthRequired` dù phiên vẫn sống.
- `captured_cookies` và `form` phải có `login_url` hoặc `verify.not_redirect_to`. Thiếu cả hai thì site trả 200 kèm trang login sẽ không bị phát hiện, và trang login bị ghi vào wiki như nội dung.
- Flow chưa có credential mà `kind` cần credential thì vẫn lưu được, nhưng `status` là `needs_credential` và không chạy.

### 5.3. Nguồn flow

- **Built-in:** `crates/vela-server/builtin-crawl-flows/*.toml`, nhúng vào binary bằng `include_str!` (liệt kê từng file) giống `builtin-skills` trong `workspace_seed.rs`, parse và validate lúc khởi động, chỉ đọc. Built-in lỗi validate làm khởi động thất bại và có test bắt.
- **Do người dùng tạo:** lưu trong bảng `crawl_flows`. Admin API nhận TOML hoặc JSON, chạy cùng bộ validate.
- Một flow built-in có thể được sao chép thành flow người dùng để chỉnh sửa. Hai flow không được trùng `id`.

### 5.4. Giới hạn có chủ đích

DSL chỉ có bốn kiểu `auth` và không có danh sách bước tự do. Site nào cần nhiều hơn mức đó thì viết thêm một strategy trong Rust, kèm test, thay vì nới DSL thành ngôn ngữ kịch bản.

## 6. Đăng nhập: `site_auth`

### 6.1. Bốn chiến lược

| `kind` | Cách làm | Khi phiên hết hạn |
|---|---|---|
| `none` | Site công khai | — |
| `header` | Lấy secret từ `crawl_flows.credential`, gửi header `header` với giá trị `<scheme> <secret>` qua `HttpAuth`; chỉ dùng HTTP. Basic auth: `scheme = "Basic"`, secret là base64 của `user:pass` | `needs_login` + thông báo |
| `captured_cookies` | Người dùng đăng nhập trên trình duyệt của mình rồi import cookie qua Admin API (JSON kiểu DevTools/extension hoặc cookies.txt). Server lưu cookie jar đã mã hoá | `needs_login` + thông báo, chờ người dùng import cookie mới |
| `form` | Server điền form login bằng `BrowserSession` role `SiteAuth`, lấy tên đăng nhập và mật khẩu từ `crawl_flows.credential`, rồi lưu cookie jar | Tự đăng nhập lại **một lần**; vẫn lỗi thì `needs_login` |

Không có đăng nhập tương tác: obscura là headless và hệ thống không dùng Chromium. Đây cũng là cách Muse đăng nhập (`import_cookie_session`). Site có 2FA hoặc captcha dùng `captured_cookies`.

### 6.2. Interface

```rust
impl SiteSessions {
    /// Trả phiên còn sống. Với `form`, tự đăng nhập nếu chưa có phiên hoặc phiên đã chết.
    pub async fn session_for(&self, flow: &CrawlFlow) -> Result<SiteSession, AuthError>;
    /// Gọi khi crawl dừng với AuthRequired; đánh dấu cookie jar hiện tại là chết.
    pub async fn invalidate(&self, flow_id: &str);
    /// captured_cookies: nhận cookie người dùng import (JSON kiểu DevTools / Netscape).
    pub async fn import_cookies(&self, flow_id: &str, jar: CookieImport) -> Result<(), AuthError>;
    pub async fn status(&self, flow_id: &str) -> AuthStatus;
}

pub enum AuthStatus { NotRequired, Ready, NeedsLogin, NeedsCredential, Unavailable(String) }

pub enum AuthError {
    NeedsHuman,
    CredentialMissing,
    LoginFailed(String),
    Browser(BrowserError),
}
```

`SiteSession` là kiểu opaque. Nó chỉ dùng được để dựng fetcher (`fetchers::build`), không có hàm nào trả giá trị cookie ra ngoài module, và `Debug` của nó luôn được redact.

### 6.3. Lưu trữ

- Không có kho credential chung theo tên; mỗi resource tự giữ bản đã seal ([ADR 0083](adr/0083-admin-managed-resource-credentials.md)). Crawl Flow theo cùng mẫu: Admin API chỉ cho ghi, giá trị đi qua `SecretResolver::seal(value, "crawl_flow:<id>")` và lưu vào `crawl_flows.credential`. Bản seal là một chuỗi JSON đã chứa ciphertext, nonce, key_version và hint; AAD gắn scope và UUID của bản ghi, nên chép bản ghi sang flow khác sẽ không giải mã được.
- `credentials::valid_input` chỉ nhận ASCII graphic (không có khoảng trắng), tối đa 32 KiB. Giá trị nhiều trường (`form`: `{username, password}`) và cookie jar được serialize JSON rồi base64 URL-safe trước khi seal, theo mẫu token bundle của `llm_gateway` (`types.rs`). Token `header` là một chuỗi không khoảng trắng; `scheme` nằm trong flow.
- Cookie jar seal với scope `crawl_session:<id>`, lưu trong bảng `crawl_sessions` (`flow_id`, `sealed_jar`, `captured_at`, `expires_at`, `state`). Jar vượt 32 KiB sau base64 → từ chối import.
- Cookie jar chỉ lưu cookie thuộc `allowed_hosts`; cookie của domain khác bị bỏ khi capture hoặc import.

### 6.4. Role browser `SiteAuth`

Thêm vào `BrowserRole` của module `browser`:

```rust
/// Mở site đã khai báo trong Crawl Flow, được mang cookie của flow đó.
SiteAuth,
```

- Chạy process hoặc container riêng, không chung với `Crawl` (web lạ) hay `Trusted` (Muse).
- Mỗi lần chạy flow mở một session riêng (một browser context), nên cookie giữa các flow không lẫn nhau.
- `SessionRequest` của role này bắt buộc có `allowed_hosts`. Session từ chối điều hướng hoặc request ra host khác. Nếu obscura hỗ trợ domain `Fetch` (ticket 01 kiểm chứng) thì chặn ở mức request; nếu không thì ít nhất chặn ở mức điều hướng và ghi rõ hạn chế này.

## 7. Lịch chạy

| Cách | Ưu | Nhược |
|---|---|---|
| **Bảng riêng + loop trong server (chọn)** | Tất định, không tốn LLM, không sửa thư viện | Thêm một màn hình quản lý flow |
| Schedule `SpawnTask` → agent gọi tool chạy flow | Dùng lại UI Jobs | Mỗi lần chạy tốn một lượt LLM chỉ để bấm nút |
| Thêm `ScheduleActionKind::RunCrawl` vào `orchestrator-flow` | Một chỗ quản lý lịch | Phải publish thư viện; thư viện dính khái niệm crawl |

Scheduler:
- Mỗi 60 giây đọc các flow `enabled` có `schedule`, tính lần chạy kế theo `timezone` bằng crate `cron` và `chrono-tz`, tính từ `queued_at` của `crawl_runs` gần nhất; flow chưa chạy lần nào thì tính từ `crawl_flows.enabled_at`. Hai crate này hiện chỉ có trong `Cargo.lock` qua `orchestrator-flow`; phải thêm vào `Cargo.toml` của `vela-server`.
- Chỉ chạy một flow tại một thời điểm trên toàn server. Lần chạy đến hạn trong lúc flow khác đang chạy thì xếp chờ, không chạy chồng.
- Một flow lỡ nhiều lần do server tắt thì khi bật lại chỉ chạy **một** lần bù.
- Shutdown huỷ lần chạy đang dở qua `CancellationToken`. Lúc khởi động, run còn `queued`/`running` từ process trước được đánh dấu `interrupted`.

## 8. Một lần chạy

```text
CrawlService::run(flow_id)
  1. Nạp flow; kiểm tra enabled, status.
  2. session = site_auth.session_for(flow)
       NeedsHuman → ghi run = needs_login, thông báo, dừng.
       CredentialMissing → ghi run = needs_credential, dừng.
  3. fetchers = fetchers::build(flow, session)
  4. known = đọc crawl_pages của flow
  5. report = web_crawl::crawl(spec, known, http, rendered, cancel)
  6. Nếu report.stop = AuthRequired và chưa retry:
       site_auth.invalidate(flow); quay lại bước 2 đúng một lần,
       giữ report.known của lần đầu làm known cho lần hai.
  7. publish::write(flow, changed của mọi lần thử)
  8. Lưu report.known cuối vào crawl_pages, ghi crawl_runs (stop_reason, số trang, lỗi).
```

Bước 7 phải ghi cả `changed` của lần thử đầu. `report.known` của lần đầu đã chứa hash mới của các trang đó, nên lần hai thấy chúng là `unchanged`; chỉ ghi `changed` của lần cuối thì các trang này không bao giờ vào wiki.

Admin "chạy ngay" tạo một dòng `crawl_runs` `queued` và trả `run_id`. Flow đó đã có run `queued` hoặc `running` → `409`, không tạo run mới.

### 8.1. Ghi vào wiki

- Đường dẫn: `sources/crawl/<flow_id>/<slug-từ-path>-<8 ký tự hash URL>.md`. Cùng URL luôn ghi cùng một file.
- Nội dung là Markdown chuyển từ phần HTML khớp `content_selector` (thiếu selector thì lấy `<main>`, rồi `<article>`, rồi `<body>`), kèm frontmatter:

```yaml
---
source_url: https://forum.example.com/c/news/123
crawl_flow: example-forum
fetched_at: 2026-11-25T07:00:12+07:00
content_hash: 3fa1…
authenticated: true
---
```

- Ghi file theo kiểu atomic: ghi file tạm cùng thư mục, tên bắt đầu bằng `.` (`sources_watch` bỏ qua file ẩn), rồi rename, để `sources_watch` không bao giờ đọc phải file dở.
- Trang lấy được sau khi đăng nhập có `authenticated: true` để sau này có thể lọc riêng.

## 9. Dữ liệu

| Bảng | Cột chính |
|---|---|
| `crawl_flows` | `id`, `definition_json` (NULL với built-in), `origin` (`builtin`/`user`), `enabled`, `enabled_at`, `credential` (bản seal, NULL nếu chưa đặt), `revision`, `created_at`, `updated_at` |
| `crawl_sessions` | `flow_id`, `sealed_jar`, `captured_at`, `expires_at`, `state` |
| `crawl_pages` | `flow_id`, `url`, `etag`, `last_modified`, `content_hash`, `links_json`, `wiki_path`, `last_seen_at`. Mỗi lần chạy chỉ ghi các URL trong `report.seen`; `last_seen_at` là lần cuối trang trả body hoặc `NotModified` |
| `crawl_runs` | `id`, `flow_id`, `trigger` (`schedule`/`manual`), `status` (`queued`/`running`/`finished`/`interrupted`), `queued_at`, `started_at`, `finished_at`, `stop_reason`, `changed`, `unchanged`, `failed`, `error` |

Flow built-in không có dòng trong `crawl_flows`, trừ khi người dùng bật/tắt nó hoặc đặt credential; khi đó dòng có `origin = builtin`, `definition_json` NULL, và chỉ lưu `enabled`, `enabled_at`, `credential`.

## 10. Bảo mật: invariant bắt buộc

- **S1** Cookie và header auth chỉ được gửi tới `allowed_hosts` của flow, ở mọi bước redirect, cả HTTP lẫn browser.
- **S2** Role `Crawl` không bao giờ mang cookie. Flow có auth chỉ dùng role `SiteAuth`.
- **S3** Mỗi flow dùng một browser context riêng; cookie giữa các flow không lẫn vào nhau.
- **S4** Mật khẩu, token, cookie chỉ được lưu ở dạng mã hoá, không đọc ngược được qua Admin API, không xuất hiện trong log, `Debug`, lỗi hay `crawl_runs.error`.
- **S5** Crawler chỉ gửi GET. Request khác chỉ có ở bước login của strategy `form`.
- **S6** `exclude` mặc định (mục 5.2) luôn được áp dụng, flow không gỡ được.
- **S7** Mỗi lần chạy thử đăng nhập lại tối đa một lần.
- **S8** Fetcher HTTP từ chối IP private, loopback, link-local ở mọi bước redirect. Lớp chặn thật cho browser vẫn là firewall của container (mục 9.3 của thiết kế module `browser`).

Chỉ nên crawl tài khoản là của mình và tôn trọng điều khoản của site. `obey_robots` mặc định bật.

## 11. Giả định cần kiểm chứng

Ticket 01 kiểm chứng trên `obscura serve`:

| # | Giả định | Nếu sai |
|---|---|---|
| A1 | `Target.createBrowserContext` tạo context cô lập cookie | Endpoint `site_auth` giới hạn 1 session và xoá toàn bộ cookie trước mỗi session |
| A2 | Có sự kiện load và `Network.responseReceived` để lấy status | `WaitUntil` chỉ còn mức `Committed`; status lấy qua HTTP |
| A3 | `Network.setCookies` / `Network.getCookies` (hoặc `Storage.*`) chạy đúng | Flow có auth chỉ crawl bằng HTTP (`render = "never"` bắt buộc); strategy `form` không dùng được |
| A4 | Domain `Fetch` chặn được request tới host ngoài danh sách | S1 với browser chỉ dựa vào chặn điều hướng + firewall; ghi rõ trong tài liệu |
| A5 | HTML render ra đủ dùng trên các site cần crawl | Flow của site đó đặt `render = "never"` |

Không có Chromium dự phòng. Giả định nào sai thì tính năng tương ứng bị thu hẹp như cột cuối, không đổi kiến trúc.

## 12. Thứ tự triển khai

Chi tiết ở [tracker](../.scratch/web-crawl/spec.md).

1. PoC obscura (A1–A5).
2. Crate `web-crawl`: lõi, robots, politeness, `HttpFetcher`, phát hiện thay đổi, `AuthRequired`.
3. `CrawlFlow`, migration, `CrawlService` với `auth = none`/`header`, ghi vào wiki, Admin API "chạy ngay".
4. Scheduler.
5. `site_auth` với `captured_cookies` qua import cookie, `needs_login` và thông báo.
6. Sau khi module `browser` được triển khai: `RenderedFetcher`, role `SiteAuth`, strategy `form`.
7. Admin Web.

Bước 2–5 không cần module `browser`. Nếu chỉ crawl bằng HTTP thì crawl theo lịch có đăng nhập bằng cookie import đã dùng được ngay sau bước 5.
