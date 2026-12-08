# Thiết kế News — tổng hợp tin tức

Quyết định: [ADR 0168](adr/0168-news-crate-and-on-demand-article-detail.md). Tracker: [`.scratch/news/`](../.scratch/news/spec.md).

## 1. Mục tiêu v1

Một page **Tin tức** trong admin web hiển thị tin thu thập từ nhiều nguồn RSS, tiêu đề tự dịch sang ngôn ngữ đã thiết lập, bấm vào bài thì xem nội dung chi tiết dạng Markdown (đã dịch nếu bật).

Ngoài v1: gom cụm sự kiện, chấm điểm độ quan trọng, bản tin TTS cho voice, HMI, binary MCP.

## 2. Ranh giới

| Thành phần | Trách nhiệm |
| --- | --- |
| Crate `crates/news` (thuần) | Tải và đọc RSS, chuẩn hóa URL, dedup, database riêng, lượt thu thập, vòng lịch, dịch (prompt, chia lô), lấy và cache chi tiết bài. Không phụ thuộc `vela-server` hay `orchestrator`. |
| `vela-server` | Cài đặt `PageSource` (qua `crate::browser`, role `News`) và `Llm` (bọc `ModelGateway`), tạo task chạy `run_schedule`, REST `/api/news/*`. |
| `apps/admin-web` | Page Tin tức và page Settings của tin tức. |

Chiều phụ thuộc duy nhất: `vela-server` → `news`. Không dùng crate `web-crawl`.

## 3. Interface của crate `news`

### 3.1 Handle `News`

```rust
let news = News::open(NewsConfig { db_path, user_agent }, Ports { pages, llm })?;
tokio::spawn(news.clone().run_schedule(cancel));   // chạy đến khi bị hủy

news.articles(&ArticleQuery { topic, source, q, page }) -> ArticlePage
news.article(id).await -> ArticleDetail       // lấy chi tiết khi xem, dịch, cache 7 ngày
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
- `article(id)` có thể mất vài giây ở lần đầu; hai lời gọi đồng thời cho cùng bài chỉ lấy và dịch một lần. Không bao giờ trả lỗi vì trang hỏng: khi đó trả `summary` RSS kèm link gốc.
- Tải RSS do crate tự làm bằng `reqwest`, với `user_agent` trung thực.

### 3.2 Port

```rust
#[async_trait]
pub trait PageSource: Send + Sync {
    async fn open(&self, url: &str) -> Result<Box<dyn LoadedPage>, PageError>;
}

#[async_trait]
pub trait LoadedPage: Send {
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

- Trang được mở **một lần**, crate thử chuỗi selector trên trang đó (mục 6). Chuỗi selector và quy tắc 1 500 ký tự nằm trong crate; bản cài đặt trong vela chỉ chuyển sang `LP.dump` / `LP.getMarkdown`.
- Prompt dịch, chia lô, đọc JSON, kiểm số phần tử nằm trong crate. Bản cài đặt `Llm` trong vela bọc `ModelGateway`.
- `Ports { llm: None }`: không có LLM, mọi nội dung hiển thị bản gốc.

### 3.3 Bên trong crate

```
crates/news/src/
  lib.rs            khai báo module + re-export
  news.rs           handle News, NewsConfig, Ports
  ports.rs          PageSource, LoadedPage, Llm
  error.rs
  feed/             tải RSS, parse, chuẩn hóa URL, tiêu đề rỗng → description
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

## 4. Dữ liệu (SQLite riêng: `news.sqlite`)

```
sources(id, name, rss_url UNIQUE, topic_id, language, enabled, translate: auto|off,
        fetch_detail, content_selector NULL, created_at)
topics(id, slug UNIQUE, name)
articles(id, source_id, url_canon UNIQUE, title, title_translated NULL, title_lang,
         summary, published_at, discovered_at)
article_details(article_id PK, markdown, markdown_translated NULL, fetched_at)  -- hết hạn sau 7 ngày
runs(id, trigger: schedule|manual, status: running|done|aborted, started_at, finished_at, stats_json)
settings(key PK, value)   -- refresh_times, target_language, llm_enabled
```

- Chỉ `article_details` chứa toàn văn, xóa sau **7 ngày** tính từ `fetched_at`.
- Chuẩn hóa URL: bỏ fragment, bỏ tham số `utm_*`, `fbclid`, `gclid`; host viết thường.
- `translate = auto` chỉ dịch khi `sources.language` khác `target_language`. Ngôn ngữ khai báo theo nguồn vì nhiều RSS không có `<language>` (VnExpress, BBC).
- `fetch_detail = false`: nguồn không lấy chi tiết qua Lightpanda (ví dụ nội dung thật nằm trong PDF); trang chi tiết hiển thị `summary` kèm link gốc.
- Tiêu đề RSS rỗng thì lấy `description` cắt khoảng 200 ký tự làm tiêu đề (Công báo).

## 5. Luồng

### 5.1 Lượt thu thập

1. Vòng lịch bắt đầu lượt (đến giờ, hoặc có yêu cầu `refresh()`), tạo `runs`. Yêu cầu `refresh()` đến trong lúc lượt đang chạy được gộp vào lượt đó.
2. Duyệt **lần lượt** từng nguồn đang bật: tải RSS (timeout từng nguồn, User-Agent trung thực dạng `NewsHub/<version>`; The Guardian trả 403 với User-Agent giả trình duyệt), chuẩn hóa, chèn bài mới. Nguồn lỗi được ghi vào `stats_json` rồi chuyển nguồn kế.
3. Nếu có `Llm` và `llm_enabled`: dịch các tiêu đề cần dịch còn thiếu theo lô 20, kể cả tiêu đề còn sót từ lượt trước.
4. Xóa `article_details` quá 7 ngày; đóng `runs`.

Khi khởi động, lượt nào còn `running` được đánh dấu `aborted`.

### 5.2 Lịch

`refresh_times` là danh sách giờ địa phương, mặc định `["07:00", "19:00"]`. `run_schedule` tính lần kế tiếp rồi ngủ đến lúc đó hoặc đến khi có yêu cầu `refresh()`; khi settings đổi thì tính lại. Nút **Làm mới ngay** gọi `refresh()` (lượt có `trigger = manual`).

### 5.3 Xem chi tiết (khi bấm)

1. Có `article_details` còn hạn thì trả về ngay.
2. Nếu chưa có: khóa theo `article_id` (người thứ hai chờ chung kết quả), mở trang qua `PageSource`, thử chuỗi selector, dịch nếu cần, lưu, rồi trả về.
3. Fetch lỗi: trả `summary` của RSS kèm link gốc, không cache. Dịch lỗi: trả Markdown gốc.

## 6. Lightpanda

- Role mới `BrowserRole::News` trong `crate::browser`, cấu hình:

  ```toml
  [browser.news]
  kind = "connect"
  endpoint = "ws://192.168.1.181:9222/"
  ```

- `PageSource` của vela mở session role `News` (chặn ảnh, media, font), `navigate` với `WaitUntil::Load`, lấy Markdown, rồi đóng session.
- Lightpanda có domain CDP riêng `LP` (mã nguồn `src/server/cdp/domains/lp.zig`, nhánh main):
  - `LP.getMarkdown { nodeId? }` → `{ markdown }`, mặc định cả document.
  - `LP.dump { format: "markdown", selector?, strip?, maxBytes? }`: Markdown của phần tử khớp `selector` (ví dụ `article`, `main`), có giới hạn kích thước.
  - `LP.getPageStatus` → `httpStatus`, `botChallenge`, `navigateError`…; dùng để phân biệt trang lỗi hoặc bị chặn bot.
  - `LP.configureLoading { images, media, … }` để tắt tải tài nguyên không cần.
- Cách lấy: nguồn có `content_selector` riêng thì dùng nó; không có thì thử `LP.dump` với lần lượt `article`, `main`; không khớp, hoặc kết quả ngắn dưới 1 500 ký tự (khớp nhầm một thẻ nhỏ, như `article` ở Tuổi Trẻ chỉ 563 ký tự), thì thử bước kế, cuối cùng là `LP.getMarkdown` cả trang. Giới hạn `maxBytes` khoảng 200 KB. Kết quả `LP.dump` nằm ở trường `content`; selector không khớp trả lỗi `-31998 InvalidParams`.
- Bảng `sources` thêm cột `content_selector NULL` (sửa được trong Settings) cho trang mà `article` còn lẫn khối thừa.
- `BrowserSession` chưa cho gửi lệnh CDP tùy ý, và module browser không mở CDP thô cho caller ngoài. Thêm method có kiểu `page_markdown(selector, max_bytes)` và `page_status()`; engine không có domain `LP` thì trả `BrowserError` "không hỗ trợ".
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

| Method | Đường dẫn | Ý nghĩa |
| --- | --- | --- |
| GET | `/api/news/articles?topic=&source=&q=&page=` | Danh sách tin, mới nhất trước |
| GET | `/api/news/articles/{id}` | Chi tiết Markdown (có thể mất vài giây) |
| POST | `/api/news/refresh` | Làm mới ngay |
| GET | `/api/news/runs/latest` | Trạng thái lượt gần nhất |
| GET/POST/PUT/DELETE | `/api/news/sources[/{id}]` | Quản lý nguồn |
| POST | `/api/news/sources/test` | Thử một URL RSS |
| GET/POST/PUT/DELETE | `/api/news/topics[/{id}]` | Quản lý chủ đề |
| GET/PUT | `/api/news/settings` | Giờ làm mới, ngôn ngữ đích, bật/tắt LLM |

## 9. Page admin web

- **Tin tức:** lọc theo chủ đề và nguồn, tìm theo tiêu đề; thẻ tin hiển thị tiêu đề (bản dịch nếu có), nguồn, giờ đăng, nhãn "đã dịch/bản gốc". Bấm thẻ thì mở chi tiết, hiển thị Markdown kèm link gốc; có trạng thái đang tải.
- **Thanh trạng thái:** lượt gần nhất, nút Làm mới ngay.
- **Settings:** bảng nguồn (thêm, sửa, xóa, bật/tắt, `translate`, chủ đề, nút thử), chủ đề, giờ làm mới, ngôn ngữ đích, bật/tắt LLM.
