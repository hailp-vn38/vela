# ADR 0199 — Tin tức và thu thập web

Status: Chấp nhận, đang áp dụng.
Gom từ: 0162, 0168, 0175, 0176.

## Quyết định

### Thu thập web

1. `web-crawl` là crate thuần: frontier, chuẩn hóa URL, scope, trích liên kết, port `PageFetcher`. Server sở hữu Crawl Flow, đăng nhập, lưu trữ, lịch và ghi nguồn wiki.

### Tin tức

2. Crate `news` sở hữu thu thập RSS, lưu trữ (`news.sqlite`), vòng lịch và dịch, qua hai port `PageSource` và `Llm`. Vòng lịch nằm trong crate vì nó chỉ phụ thuộc settings của chính crate; server chỉ tạo task chạy nó.
3. Mỗi lượt thu thập chỉ dịch tiêu đề. Bấm làm mới khi đang có lượt thì gộp vào lượt đó.
4. Sau lượt thu thập, crate tải sẵn nội dung bài trong 7 ngày gần nhất, 2 bài song song, mỗi bài thử tối đa 3 lần. Trình duyệt không sẵn sàng thì chờ 10 phút và không tính là một lần thử.
5. Bài ngoại ngữ tải đủ được tóm tắt sẵn. Tóm tắt phải kết thúc bằng `[END]`; thiếu thì coi là bị cắt và không lưu.
6. Dịch toàn văn chỉ khi có người mở bài, tối đa 40.000 ký tự. Không có LLM thì hiện bản gốc.
7. Toàn văn giữ 7 ngày; tiêu đề và tóm tắt mặc định 90 ngày.
8. URL nguồn và link bài là dữ liệu không tin cậy: từ chối địa chỉ nội bộ trước khi tải.
9. Sửa nguồn và cài đặt dùng lần ghi cuối, không có `If-Match` và audit trung tâm, vì database này độc lập và không giữ credential.

### Thiết bị

10. `GET /voice/news` trả tin đã chọn sẵn, tối đa tám tin mỗi chủ đề. `GET /voice/news/photos/{id}` trả ảnh 720×316, ba byte mỗi điểm theo thứ tự lam, lục, đỏ, để panel không cần giải mã ảnh.
11. Thiết bị được nhận theo `Device-Id` đã đăng ký và đang bật, không cần Bearer token.
12. Đọc tin dùng `direct_speech` ([ADR 0181](0181-turns-speech-output-and-barge-in.md)).

## Lựa chọn đã loại

- Chỉ tải nội dung khi mở bài: lần mở đầu phải chờ lâu. Đã làm và thay.
- Dùng `web-crawl` cho tin tức: RSS và một trang mỗi bài không cần frontier.

## Hệ quả

- Tin tức chỉ có trong bản sao lưu hằng ngày, không có trong bundle xuất từ Admin ([ADR 0192](0192-database-secrets-privacy-and-backup.md)).
- Dấu `[END]` chỉ phát hiện câu trả lời bị cắt, không phát hiện model bỏ sót ý.
- Người trong mạng biết `Device-Id` thì đọc được danh sách tin; tin là dữ liệu công khai.
