# Thiết kế News — tổng hợp tin tức

Quyết định: [ADR 0168](adr/0168-news-crate-and-on-demand-article-detail.md), [ADR 0175](adr/0175-news-content-fetched-ahead.md), [ADR 0176](adr/0176-news-for-devices.md). Tracker: [`.scratch/news/`](../.scratch/news/spec.md).

## 1. Mục tiêu v1

Một page **Tin tức** trong admin web hiển thị tin thu thập từ nhiều nguồn RSS, tiêu đề tự dịch sang ngôn ngữ đã thiết lập, bấm vào bài thì xem nội dung chi tiết dạng Markdown (đã dịch nếu bật).

Ngoài v1: gom cụm sự kiện, chấm điểm độ quan trọng, bản tin TTS cho voice, HMI, binary MCP.

## 2. Ranh giới

| Thành phần | Trách nhiệm |
| --- | --- |
| Crate `crates/news` (thuần) | Tải và đọc RSS, chuẩn hóa URL, dedup, database riêng, lượt thu thập, vòng lịch, dịch (prompt, chia lô), lấy và cache chi tiết bài. Không phụ thuộc `vela-server` hay `orchestrator`. |
| `vela-server` | Cài đặt `PageSource` (qua `crate::browser`, role `News`) và `Llm` (bọc `ModelGateway`), tạo task chạy `run_schedule`, REST `/api/admin/news/*`. |
| `apps/admin-web` | Page Tin tức và page Settings của tin tức. |

Chiều phụ thuộc duy nhất: `vela-server` → `news`. Không dùng crate `web-crawl`.

## 3. Interface của crate `news`

### 3.1 Handle `News`

```rust
let news = News::open(NewsConfig { db_path, user_agent, allow_private_hosts: false }, Ports { pages, llm })?;
tokio::spawn(news.clone().run_schedule(cancel));   // chạy đến khi bị hủy

news.articles(&ArticleQuery { topic, source, q, page }) -> ArticlePage
news.article(id).await -> ArticleDetail       // chi tiết theo ngôn ngữ đích, cache 7 ngày
news.article_without_translating(id).await     // như trên nhưng không chờ dịch
news.headlines() -> Headlines                  // tin chọn sẵn cho thiết bị, theo chủ đề
news.article_photo(id).await                   // ảnh 720×316, byte lam-lục-đỏ; None khi không dùng được
news.refresh()                                 // trả về ngay; đang chạy thì gộp vào lượt đó
news.latest_run() -> Option<RunSummary>
news.sources() -> Sources<'_>                  // list / add / update / remove / test_feed(url)
news.topics()  -> Topics<'_>
news.settings() / news.update_settings(patch)
```

Điều caller cần biết:

- `News` rẻ khi `clone` (bên trong là `Arc`).
- Phải có một task chạy `run_schedule`; không có thì `refresh()` và lịch không chạy. Vòng lịch là nơi duy nhất thực hiện lượt thu thập, `refresh()` chỉ gửi yêu cầu vào vòng đó. Đang có lượt chạy thì yêu cầu được gộp, không tạo lượt mới.
- `update_settings` đổi `refresh_times` thì vòng lịch tính lại lần chạy kế ngay.
- `article(id)` có thể mất vài giây ở lần đầu, tối đa khoảng 90 giây khi phải dịch bài dài (mục 5.4); hai lời gọi đồng thời cho cùng bài chỉ lấy và dịch một lần. Trả `NewsError::NotFound` khi không có bài `id`; trang hỏng hoặc bị chặn không phải lỗi: khi đó trả `summary` RSS kèm link gốc.
- Tải RSS do crate tự làm bằng `reqwest`, với `user_agent` trung thực.
- Mọi URL do người dùng nhập hoặc lấy từ RSS đều qua kiểm tra địa chỉ (mục 4.1). `allow_private_hosts = true` chỉ dùng trong test (RSS từ server axum `127.0.0.1`).

### 3.2 Port

```rust
#[async_trait]
pub trait PageSource: Send + Sync {
    /// Lỗi khi không tải được, HTTP status khác 2xx (`PageError::Status`),
    /// trang chặn bot (`PageError::Blocked`) hoặc trang đích là địa chỉ nội bộ.
    async fn open(&self, url: &str) -> Result<Box<dyn LoadedPage>, PageError>;
}

#[async_trait]
pub trait LoadedPage: Send + Sync {
    /// `None` = selector không khớp. `selector = None` = cả trang.
    async fn markdown(&self, selector: Option<&str>, max_bytes: u32)
        -> Result<Option<String>, PageError>;
    async fn close(self: Box<Self>);
}

#[async_trait]
pub trait Llm: Send + Sync {
    async fn complete(&self, system: &str, user: &str) -> Result<String, LlmError>;
}
```

`LoadedPage` is `Sync` because its asynchronous `markdown(&self, ...)` calls must remain `Send` when the server runs them in request tasks.

- Trang được mở **một lần**, crate thử chuỗi selector trên trang đó (mục 6). Chuỗi selector và quy tắc 1 500 ký tự nằm trong crate; bản cài đặt trong vela chỉ chuyển sang `LP.dump` / `LP.getMarkdown`.
- Trang lỗi chỉ được nhận diện ở `open`: bản cài đặt trong vela kiểm `PageLoad.http_status` và `page_status()` (`httpStatus`, `botChallenge`, `navigateError`) rồi trả `PageError`, nên trang 403, trang chặn bot hay trang báo lỗi không bao giờ vào cache.
- Prompt dịch, chia lô, chia đoạn Markdown, đọc JSON, kiểm số phần tử nằm trong crate. Bản cài đặt `Llm` trong vela bọc `ModelGateway`.
- `Ports { llm: None }`: không có LLM, mọi nội dung hiển thị bản gốc.

### 3.3 Bên trong crate

```
crates/news/src/
  lib.rs            khai báo module + re-export
  news.rs           handle News, NewsConfig, Ports
  ports.rs          PageSource, LoadedPage, Llm
  error.rs
  feed/             tải RSS, parse, chuẩn hóa URL, tiêu đề rỗng → description
  address.rs        kiểm tra URL công khai (mục 4.1)
  collect/          một lượt: lần lượt từng nguồn, chèn bài, dịch tiêu đề còn thiếu
  detail/           chuỗi selector, chống xử lý trùng theo article_id, cache 7 ngày, dịch Markdown
  translate/        prompt, chia lô, đọc JSON
  schedule/         tính giờ chạy kế, vòng lặp, kênh refresh
  store/            rusqlite, migration
    defaults.rs     4 chủ đề + 14 nguồn mặc định
  test_support.rs   (feature `test-support`) FakePages, FakeLlm
```

- Thời gian hiện tại vào qua seam nội bộ `Clock` (không public), để test hạn 7 ngày và giờ chạy không phải chờ thật.
- Test qua interface công khai ở `crates/news/tests/`: RSS từ server axum cục bộ, `FakePages`, `FakeLlm`, SQLite trong thư mục tạm.
- Test REST chạy cạnh router tại `crates/vela-server/src/app/admin/news/tests.rs`, dùng router HTTP thật để kiểm tra xác thực, CRUD và scheduler với `FakePages`/`FakeLlm`; `AppState` giữ slot News riêng tư nên integration harness chung không thể thay dependency.

## 4. Dữ liệu (SQLite riêng: `news.sqlite`)

```
sources(id, name, rss_url UNIQUE, topic_id, language, enabled, translate: auto|off,
        fetch_detail, content_selector NULL, created_at)
topics(id, slug UNIQUE, name)
articles(id, source_id, url_canon UNIQUE, title, title_translated NULL,
         title_translated_lang NULL, summary, published_at, discovered_at,
         detail_status: pending|ready|partial|failed, detail_error NULL, detail_attempts,
         ai_summary NULL, ai_summary_lang NULL)
article_details(article_id PK, markdown, markdown_translated NULL,
                markdown_translated_lang NULL, fetched_at)  -- hết hạn sau 7 ngày
deleted_articles(url_canon PK, deleted_at)  -- URL đã xóa, giữ 90 ngày
runs(id, trigger: schedule|manual, status: running|done|aborted, started_at, finished_at, stats_json)
settings(key PK, value)   -- refresh_times, timezone, target_language, llm_enabled, llm_provider, retention_days
```

- Chỉ `article_details` chứa toàn văn, xóa sau **7 ngày** tính từ `fetched_at`.
- `articles` (tiêu đề, summary) xóa sau `retention_days` ngày tính từ `discovered_at` (chọn 1–7 trong Settings, mặc định **90**), kèm `article_details` của bài đó. Đổi `retention_days` thì xóa ngay, không chờ lượt kế. URL đã xóa nằm trong `deleted_articles` 90 ngày để feed còn giữ mục đó không chèn lại bài.
- Bản dịch chỉ được dùng khi cột `*_translated_lang` bằng `target_language` hiện tại. Đổi ngôn ngữ đích thì bản dịch cũ coi như thiếu: lượt thu thập kế dịch lại tiêu đề, lần mở bài kế dịch lại Markdown và ghi đè.
- `url_canon` duy nhất trên mọi nguồn: bài xuất hiện ở hai feed chỉ thuộc nguồn (và chủ đề) đã chèn nó trước. Lọc theo chủ đề có thể thiếu bài đó; chấp nhận ở v1.
- Chuẩn hóa URL: bỏ fragment, bỏ tham số `utm_*`, `fbclid`, `gclid`; host viết thường.
- `translate = auto` chỉ dịch khi `sources.language` khác `target_language`. Ngôn ngữ khai báo theo nguồn vì nhiều RSS không có `<language>` (VnExpress, BBC).
- `fetch_detail = false`: nguồn không lấy chi tiết qua Lightpanda (ví dụ nội dung thật nằm trong PDF); trang chi tiết hiển thị `summary` kèm link gốc.
- Tiêu đề RSS rỗng thì lấy `description` cắt khoảng 200 ký tự làm tiêu đề (Công báo).

### 4.1 Kiểm tra địa chỉ

URL nguồn (`rss_url`, `test_feed`) do người dùng nhập và link bài lấy từ RSS đều là dữ liệu không tin cậy, trong khi server và Lightpanda nằm trong mạng nội bộ.

- Chỉ nhận `http`/`https`.
- Tải RSS: phân giải host rồi bỏ địa chỉ private, loopback, link-local, unspecified, multicast trước khi kết nối; redirect cũng qua kiểm tra này. Quy tắc giống `web-crawl/src/http.rs`; crate `news` chép lại khoảng 20 dòng thay vì phụ thuộc `web-crawl` (ADR 0168).
- Mở bài: crate kiểm URL trước khi gọi `PageSource`. Lightpanda tự phân giải DNS, nên bản cài đặt trong vela kiểm thêm host của `PageLoad.final_url` sau `navigate` và trả `PageError` nếu là địa chỉ nội bộ, dùng chung `news::is_blocked_ip`. Request tới địa chỉ nội bộ qua redirect vẫn có thể đã được gửi; chỉ nội dung không bị đọc ra. Chấp nhận ở v1 vì Lightpanda chỉ đọc trang, không mang cookie.
- `allow_private_hosts = true` bỏ kiểm tra này, chỉ cho test.

## 5. Luồng

### 5.1 Lượt thu thập

1. Vòng lịch bắt đầu lượt (đến giờ, hoặc có yêu cầu `refresh()`), tạo `runs`. Yêu cầu `refresh()` đến trong lúc lượt đang chạy được gộp vào lượt đó.
2. Duyệt **lần lượt** từng nguồn đang bật: tải RSS (timeout từng nguồn, User-Agent trung thực dạng `NewsHub/<version>`; The Guardian trả 403 với User-Agent giả trình duyệt), chuẩn hóa, chèn bài mới. Nguồn lỗi được ghi vào `stats_json` rồi chuyển nguồn kế.
3. Nếu có `Llm` và `llm_enabled`: dịch bằng provider `llm_provider` (provider ref của một LLM chat trong database hoặc LLM Gateway; rỗng là Server Provider Default của `llm`), dịch các tiêu đề cần dịch mà chưa có bản dịch theo `target_language` hiện tại, theo lô 20, kể cả tiêu đề còn sót từ lượt trước.
4. Xóa `article_details` quá 7 ngày và `articles` quá `retention_days`; đóng `runs`.

Khi khởi động, lượt nào còn `running` được đánh dấu `aborted`.

### 5.2 Lịch

`refresh_times` là danh sách giờ theo múi giờ `timezone` (tên IANA, mặc định `Asia/Ho_Chi_Minh`), mặc định `["07:00", "19:00"]`. Không dùng múi giờ của process vì container thường chạy UTC. `run_schedule` tính lần kế tiếp rồi ngủ đến lúc đó hoặc đến khi có yêu cầu `refresh()`; khi settings đổi thì tính lại. Nút **Làm mới ngay** gọi `refresh()` (lượt có `trigger = manual`).

### 5.3 Tải sẵn và tóm tắt

Chạy cạnh vòng lịch: lúc khởi động, sau mỗi lượt thu thập và khi đổi settings.

1. Tải Markdown gốc của bài `pending`, hoặc `failed` dưới 3 lần thử, phát hiện trong 7 ngày gần nhất, thuộc nguồn đang bật có `fetch_detail`. Bài mới trước, 2 bài song song, cùng cách lấy như bước 2 của mục 5.4.
2. Ghi `detail_status`: `ready` khi một selector cho từ 1 500 ký tự, `partial` khi ngắn hơn hoặc phải lấy cả trang, `failed` kèm `detail_error` (`blocked`, `timeout`, `empty`, `failed`, `http_<status>`).
3. Browser không sẵn sàng (`PageError::Unavailable`): dừng, giữ `pending`, thử lại sau 10 phút.
4. Nếu bật LLM: tóm tắt bài `ready` khác ngôn ngữ đích và chưa có `ai_summary` theo ngôn ngữ hiện tại. Gửi toàn bộ Markdown; câu trả lời thiếu dòng cuối `[END]` bị bỏ. Ba lỗi LLM liên tiếp thì dừng đến lần chạy kế.

### 5.4 Xem chi tiết (khi bấm)

1. Có `article_details` còn hạn thì dùng nó; nếu cần dịch mà chưa có bản dịch theo `target_language` hiện tại thì chỉ dịch lại (bước 3), không tải lại trang.
2. Nếu chưa có: khóa theo `article_id` (người thứ hai chờ chung kết quả), kiểm URL (mục 4.1), mở trang qua `PageSource` (timeout 20 giây), thử chuỗi selector, lưu Markdown gốc.
3. Dịch nếu cần: chia Markdown theo đoạn thành phần khoảng 6 000 ký tự, dịch lần lượt từng phần. Chỉ dịch bài tối đa 40 000 ký tự; dài hơn thì hiển thị bản gốc. Tổng thời gian dịch tối đa 60 giây.
4. Fetch lỗi (kể cả status khác 2xx, chặn bot, địa chỉ nội bộ): trả `summary` của RSS kèm link gốc, không cache. Dịch lỗi hoặc quá thời gian: trả Markdown gốc, không lưu bản dịch; lần mở kế thử dịch lại.

## 6. Lightpanda

- Role mới `BrowserRole::News` trong `crate::browser`. Endpoint đặt ở **Hệ thống → Cài đặt hệ thống** → *Endpoint trình duyệt*.

- Role `News` giống `Crawl`: không cookie, `allowed_hosts` rỗng (policy chỉ cho `allowed_hosts` ở `SiteAuth`).
- `PageSource` của vela mở session role `News`, `navigate` với `WaitUntil::Load`, kiểm status và địa chỉ (mục 3.2, 4.1), lấy Markdown, rồi đóng session.
- Lightpanda chỉ cho một browser context trên mỗi kết nối CDP, nên mỗi session dùng một kết nối riêng và đóng khi xong. Không mở được session là lỗi của browser (`PageError::Unavailable`), không tính vào bài.
- Không chặn tài nguyên bằng `block_resources`: cơ chế đó bật `Fetch.enable`, chưa kiểm chứng trên Lightpanda. Thay vào đó session gọi `LP.configureLoading` tắt ảnh và media (method có kiểu `limit_loading()`).
- Lightpanda có domain CDP riêng `LP` (mã nguồn `src/server/cdp/domains/lp.zig`, nhánh main):
  - `LP.getMarkdown { nodeId? }` → `{ markdown }`, mặc định cả document.
  - `LP.dump { format: "markdown", selector?, strip?, maxBytes? }`: Markdown của phần tử khớp `selector` (ví dụ `article`, `main`), có giới hạn kích thước.
  - `LP.getPageStatus` → `httpStatus`, `botChallenge`, `navigateError`…; dùng để phân biệt trang lỗi hoặc bị chặn bot.
  - `LP.configureLoading { images, media, … }` để tắt tải tài nguyên không cần.
- Cách lấy: thử lần lượt `content_selector` của nguồn (nếu có), `article`, `main` bằng `LP.dump`. Kết quả đầu tiên từ 1 500 ký tự trở lên được dùng. Nếu không có kết quả nào đủ dài (khớp nhầm một thẻ nhỏ, như `article` ở Tuổi Trẻ chỉ 563 ký tự, hoặc tin ngắn thật) thì dùng kết quả dài nhất trong các selector đã khớp; chỉ khi không selector nào khớp mới dùng `LP.getMarkdown` cả trang, vốn lẫn menu. Giới hạn `maxBytes` khoảng 200 KB. Kết quả `LP.dump` nằm ở trường `content`; selector không khớp trả lỗi `-31998 InvalidParams`.
- Bảng `sources` thêm cột `content_selector NULL` (sửa được trong Settings) cho trang mà `article` còn lẫn khối thừa.
- `BrowserSession` chưa cho gửi lệnh CDP tùy ý, và module browser không mở CDP thô cho caller ngoài. Thêm method có kiểu `page_markdown(selector, max_bytes)`, `page_status()` và `limit_loading()`.
- Phát hiện domain `LP` một lần khi kết nối, trong `probe_capabilities` hiện có: gọi `LP.version` (Lightpanda có thể không có `Schema.getDomains`) và ghi `BrowserCapabilities.lp`. Không có thì các method trên trả `BrowserError` "không hỗ trợ" ngay, không gửi lệnh.
- Đã kiểm chứng trên Lightpanda 1.0.7 (issue 01): đủ các lệnh trên; tải trang 0,5–5 giây.

## 7. Nguồn mặc định

Chèn khi tạo database lần đầu; sau đó người dùng sửa trong Settings, không chèn lại. Kiểm tra ngày 2026-12-08: mọi RSS trả 200 với User-Agent `NewsHub`, selector thử trên một bài thật bằng Lightpanda 1.0.7.

Chủ đề: `technology` Công nghệ & Kỹ thuật, `finance` Tài chính & Kinh tế, `world_politics` Chính trị & Thế giới, `vietnam` Thông tin trong nước.

| Chủ đề | Nguồn | RSS | Ngôn ngữ | `content_selector` | Ghi chú |
| --- | --- | --- | --- | --- | --- |
| technology | IEEE Spectrum | `https://spectrum.ieee.org/feeds/feed.rss` | en | `.body-description` | `article` chỉ là khối tiêu đề |
| technology | Hackaday | `https://hackaday.com/blog/feed/` | en | `.entry-content` | `article` lẫn phần chia sẻ |
| technology | CNX Software | `https://www.cnx-software.com/feed/` | en | `.entry-content` | |
| technology | VnExpress – Khoa học công nghệ | `https://vnexpress.net/rss/khoa-hoc-cong-nghe.rss` | vi | — | `article` sạch |
| finance | BBC Business | `https://feeds.bbci.co.uk/news/business/rss.xml` | en | — | `article` sạch |
| finance | VnExpress – Kinh doanh | `https://vnexpress.net/rss/kinh-doanh.rss` | vi | — | |
| finance | Tuổi Trẻ – Kinh doanh | `https://tuoitre.vn/rss/kinh-doanh.rss` | vi | `.detail-content` | `article` chỉ 563 ký tự |
| world_politics | BBC World | `https://feeds.bbci.co.uk/news/world/rss.xml` | en | — | |
| world_politics | The Guardian – World | `https://www.theguardian.com/world/rss` | en | — | 403 nếu User-Agent giả trình duyệt |
| world_politics | Al Jazeera English | `https://www.aljazeera.com/xml/rss/all.xml` | en | — | không có `article`, rơi về `main` |
| world_politics | VnExpress – Thế giới | `https://vnexpress.net/rss/the-gioi.rss` | vi | — | |
| vietnam | VnExpress – Thời sự | `https://vnexpress.net/rss/thoi-su.rss` | vi | — | |
| vietnam | Tuổi Trẻ – Thời sự | `https://tuoitre.vn/rss/thoi-su.rss` | vi | `.detail-content` | |
| vietnam | Công báo Chính phủ – Văn bản mới | `https://congbao.chinhphu.vn/cac-van-ban-moi-ban-hanh.rss` | vi | — | `fetch_detail = false`: toàn văn là PDF; RSS có `<title>` rỗng |

Các nguồn tiếng Việt để `translate = auto` (không dịch khi ngôn ngữ đích là `vi`); nguồn tiếng Anh cũng `auto`.

## 8. REST (vela-server)

Route cho trang quản trị nằm dưới `/api/admin/` và cần đăng nhập admin như các route admin khác. Hai route cho thiết bị ở [mục 8.1](#81-cho-thiết-bị).

| Method | Đường dẫn | Ý nghĩa |
| --- | --- | --- |
| GET | `/api/admin/news/articles?topic=&source=&q=&page=` | Danh sách tin, mới nhất trước; `q` tìm trong tiêu đề gốc và bản dịch |
| GET | `/api/admin/news/articles/{id}` | Chi tiết Markdown (tối đa khoảng 90 giây khi phải tải và dịch); `?translate=false` trả bản gốc ngay kèm `translation_pending`; 404 khi không có bài |
| POST | `/api/admin/news/refresh` | Làm mới ngay; 202 kèm `run_id` nếu lượt đã bắt đầu, nếu chưa thì `null` |
| GET | `/api/admin/news/runs/latest` | Trạng thái lượt gần nhất |
| GET/POST/PUT/DELETE | `/api/admin/news/sources[/{id}]` | Quản lý nguồn |
| POST | `/api/admin/news/sources/test` | Thử một URL RSS |
| GET/POST/PUT/DELETE | `/api/admin/news/topics[/{id}]` | Quản lý chủ đề |
| GET/PUT | `/api/admin/news/settings` | Giờ làm mới, múi giờ, ngôn ngữ đích, bật/tắt LLM, provider LLM, số ngày giữ bài |
| GET | `/api/admin/news/llm-providers` | Các LLM chat trong config và bảng `providers` của database, theo catalog đã nạp vào model gateway (`key` là provider ref, `name`, `model`, `is_default`) |

Các route News dưới `/api/admin/` đều yêu cầu Admin Web Token. CRUD nguồn, chủ đề và settings là ngoại lệ có chủ đích với `If-Match`/`admin_audit_events`: chúng ghi vào `news.sqlite` riêng, không thể commit cùng transaction với control-plane DB; dữ liệu này không chứa credential hay quyền truy cập. Khi có nhiều client sửa đồng thời, lần ghi sau cùng thắng. Dữ liệu News không nằm trong backup của control plane; xem ADR 0168.

`POST /refresh` trả `503 news_scheduler_unavailable` nếu background scheduler chưa chạy hoặc server đang dừng. Nếu được nhận, body có `run_id` của lượt hiện hành hoặc `null` cho lượt đang được khởi động.

Admin Web poll mỗi giây tối đa 10 phút. Nếu lượt vẫn chạy, UI mở lại nút và báo trạng thái; bấm lại sẽ theo dõi tiếp lượt hiện hành, còn collection vẫn tiếp tục trên server.

Route chi tiết bài cần timeout phía server lớn hơn 90 giây nếu router có timeout chung ngắn hơn.

### 8.1 Cho thiết bị

Header `Device-Id` của thiết bị đã đăng ký và đang bật, không cần token ([ADR 0176](adr/0176-news-for-devices.md)).

| Method | Đường dẫn | Ý nghĩa |
| --- | --- | --- |
| GET | `/voice/news` | `{fetched_at, topics: [{slug, name, items: [{id, title, summary, source, published_at, discovered_at, has_image}]}]}`; giờ là giây Unix |
| GET | `/voice/news/photos/{id}` | 720×316×3 byte lam, lục, đỏ |

Lỗi trả `{"error": {"code": ...}}`: 400 `invalid_device_identity`, 403 `device_not_admitted`, 404 `not_found` hoặc `no_photo`, 502 `news_upstream_failed`, 503.

## 9. Page admin web

- **Tin tức:** lọc theo chủ đề và nguồn, tìm theo tiêu đề; thẻ tin hiển thị tiêu đề (bản dịch nếu có), nguồn, giờ đăng, nhãn "đã dịch/bản gốc" và nhãn `detail_status`. Bấm thẻ thì mở chi tiết: tóm tắt AI (nếu có), Markdown gốc, rồi thay bằng bản dịch khi xong; kèm link gốc.
- **Thanh trạng thái:** lượt gần nhất, nút Làm mới ngay.
- **Settings:** bảng nguồn (thêm, sửa, xóa, bật/tắt, `translate`, chủ đề, `content_selector`, `fetch_detail`, tỷ lệ bài lấy được, nút thử), chủ đề, giờ làm mới, múi giờ, ngôn ngữ đích, bật/tắt LLM, mốc xóa bài cũ.
