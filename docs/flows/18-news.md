# Tin tức (News)

Flow thu thập tin RSS, dịch tiêu đề và mở chi tiết bài trong admin web. Thiết kế đầy đủ ở [news-design.md](../news-design.md).

## Boundary

- **Vào:** vòng lịch `run_schedule` đến giờ `refresh_times` (theo `timezone`), Admin bấm **Làm mới ngay** (`POST /api/admin/news/refresh`), Admin mở một bài (`GET /api/admin/news/articles/{id}`), hoặc thiết bị lấy tin chọn sẵn và ảnh (`GET /voice/news`, `/voice/news/photos/{id}`, [ADR 0176](../adr/0176-news-for-devices.md)).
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

## Test contract

- `crates/news/tests/prefetch.rs`: tải sẵn, trạng thái, số lần thử, tóm tắt.
- `crates/news/tests/`: thu thập, lịch, chi tiết bài, chặn địa chỉ.
- `crates/vela-server/src/app/admin/news/tests.rs`: auth, danh sách/lọc, chi tiết/404, refresh, CRUD, scheduler dừng khi tắt.
- `crates/vela-server/src/app/transport/news_tests.rs`: thiết bị lấy tin, thiết bị lạ bị từ chối.
- `crates/vela-server/src/services/news/*_tests.rs`: browser role News và adapter LLM.
