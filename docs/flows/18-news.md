# Tin tức (News)

Flow thu thập tin RSS, dịch tiêu đề và mở chi tiết bài trong admin web. Quyết định: [ADR 0199](../adr/0199-news-and-web-collection.md). API quản trị: [admin-api](../reference/admin-api.md#15-news).

## Boundary

- **Vào:** vòng lịch `run_schedule` đến giờ `refresh_times` (theo `timezone`), Admin bấm **Làm mới ngay** (`POST /api/admin/news/refresh`), Admin mở một bài (`GET /api/admin/news/articles/{id}`), hoặc thiết bị lấy tin chọn sẵn và ảnh (`GET /voice/news`, `/voice/news/photos/{id}`, [ADR 0199](../adr/0199-news-and-web-collection.md)).
- **Ra:** bài mới trong `news.sqlite`, tiêu đề đã dịch, Markdown chi tiết (cache 7 ngày), một dòng `runs` cho mỗi lượt.
- **Không gồm:** ghi vào wiki, đẩy thông báo cho thiết bị, chạy phân tán.

## Sequence

```mermaid
flowchart TD
    A["Startup mở News, spawn run_schedule(stopping)"] --> B{"Đến giờ hoặc refresh()"}
    B --> C["Tạo runs (running)"]
    C --> D["Tải RSS lần lượt từng nguồn, kiểm địa chỉ"]
    D --> E["Dịch tiêu đề theo lô 20 nếu bật LLM"]
    E --> F["Xóa chi tiết quá 7 ngày, bài quá retention_days"]
    F --> G["Đóng runs: done"]
    G --> N["Tải sẵn Markdown, 2 bài song song, ghi detail_status"]
    N --> O["Tóm tắt bài ready khác ngôn ngữ đích"]
    B -- "stopping bị hủy" --> H["Dừng vòng lịch; lượt dở ghi aborted"]
    I["Admin mở bài"] --> J{"Có cache còn hạn?"}
    J -- "Có" --> K["Trả Markdown, dịch lại nếu thiếu bản dịch"]
    J -- "Không" --> L["Browser role News: selector, ≥1 500 ký tự, hoặc dài nhất, hoặc cả trang"]
    L --> K
    L -- "Lỗi" --> M["Trả summary RSS + link gốc, không cache"]
```

## Invariants

- Mỗi lúc chỉ một lượt thu thập; `refresh()` trong lúc chạy được gộp vào lượt đó.
- URL nguồn và link bài là dữ liệu không tin cậy: chỉ `http`/`https`, chặn địa chỉ nội bộ bằng `news::is_blocked_ip`, kiểm cả `final_url` sau khi browser điều hướng.
- Tải sẵn không kéo dài lượt thu thập; browser không sẵn sàng thì bài giữ `pending`.
- Tóm tắt bị cắt (thiếu `[END]`) không được lưu.
- Lượt còn `running` khi mở database được đánh dấu `aborted`.
- Settings lịch sai thì vòng lịch ghi cảnh báo và thử lại sau 60 giây.

## Dữ liệu và giới hạn

| Mục | Giá trị |
| --- | --- |
| Lịch mặc định | 07:00 và 19:00, `Asia/Ho_Chi_Minh` |
| Giữ bài | Tiêu đề và tóm tắt 90 ngày (`retention_days`), toàn văn 7 ngày |
| URL đã xóa | Nhớ 90 ngày, để feed còn mục đó không chèn lại bài |
| Mở trang | Timeout 20 giây, Markdown tối đa khoảng 200 KB |
| Dịch khi mở bài | Bài tối đa 40.000 ký tự, chia đoạn 6.000 ký tự, tổng 60 giây |
| Tóm tắt | 180 giây mỗi bài; ba lỗi LLM liên tiếp thì dừng đến lần sau |

- `url_canon` là duy nhất trên mọi nguồn: bài có ở hai feed chỉ thuộc nguồn chèn trước. Chuẩn hóa bỏ fragment, `utm_*`, `fbclid`, `gclid`.
- Chuỗi selector: `content_selector` của nguồn, rồi `article`, rồi `main`; không khớp cái nào thì lấy cả trang. Trang có `article` lẫn khối thừa thì đặt `content_selector` cho nguồn.
- `fetch_detail = false` dành cho nguồn mà toàn văn không phải HTML (ví dụ PDF): trang chi tiết chỉ hiện tóm tắt RSS và link gốc.
- Ngôn ngữ khai theo nguồn, vì nhiều RSS không có `<language>`. Đổi ngôn ngữ đích thì bản dịch cũ coi như thiếu và được dịch lại.
- Server trả mã trạng thái khác 2xx, trang chặn bot hoặc địa chỉ nội bộ là lỗi tải: không lưu vào cache.
- Database có sẵn bốn chủ đề và 14 nguồn khi tạo lần đầu (`crates/news/src/store/defaults.rs`).

## Cho thiết bị

Cần header `Device-Id` của thiết bị đã đăng ký và đang bật; không cần token.

| Đường dẫn | Trả về |
| --- | --- |
| `GET /voice/news` | `{fetched_at, topics: [{slug, name, items: [{id, title, summary, source, published_at, discovered_at, has_image}]}]}`; giờ là giây Unix |
| `GET /voice/news/photos/{id}` | 720×316×3 byte theo thứ tự lam, lục, đỏ |

Lỗi: 400 `invalid_device_identity`, 403 `device_not_admitted`, 404 `not_found` hoặc `no_photo`, 502 `news_upstream_failed`, 503.

## Test contract

- `crates/news/tests/prefetch.rs`: tải sẵn, trạng thái, số lần thử, tóm tắt.
- `crates/news/tests/`: thu thập, lịch, chi tiết bài, chặn địa chỉ.
- `crates/vela-server/src/app/admin/news/tests.rs`: auth, danh sách/lọc, chi tiết/404, refresh, CRUD, scheduler dừng khi tắt.
- `crates/vela-server/src/app/transport/news_tests.rs`: thiết bị lấy tin, thiết bị lạ bị từ chối.
- `crates/vela-server/src/services/news/*_tests.rs`: browser role News và adapter LLM.
