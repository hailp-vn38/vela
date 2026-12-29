# ADR 0196 — Wiki: vault Markdown, tìm kiếm, graph và hỏi đáp

Status: Chấp nhận, đang áp dụng. Chart nhúng spec chưa có trong code.
Gom từ: 0117-knowledge-core-plugin-adapter, 0118, 0120, 0121, 0122, 0124, 0138, 0139, 0149.

## Quyết định

### Lưu trữ

1. Vault Markdown là nguồn sự thật. `sources/` giữ nội dung gốc, `wiki/` giữ trang do agent viết. Thư mục là thư mục thật trên đĩa.
2. Index ở `<vault>/.wiki/wiki.sqlite` chỉ là phép chiếu và dựng lại được. Xóa nó không mất dữ liệu.
3. Chỉ crate `wiki` ghi vault. Agent, Hỏi wiki và MCP dùng chung một catalog tool; quyền ghi là chính sách của bên gọi.
4. Lịch sử vault nằm ở Git. Crate điều phối sync và merge; server chạy lệnh `git`.
5. Bằng chứng (wiki) tách khỏi dữ kiện cá nhân (Memory, [ADR 0198](0198-memory-core.md)).

### Tìm kiếm và graph

6. Tìm kiếm kết hợp FTS5 bm25 và vector, trộn bằng RRF. Truy vấn của người dùng hoặc model không bao giờ là cú pháp `MATCH` trực tiếp.
7. Cạnh của graph chỉ đến từ liên kết trong Markdown. Model không được thêm nút hay cạnh.

### Hỏi wiki

8. Hỏi wiki chạy trong request SSE, chỉ có tool đọc, và không phải Task. Mỗi câu tối đa 6 vòng tool, 90 giây, 15 giây mỗi tool.
9. Trích dẫn chỉ được giữ khi trang đó thật sự đã được đọc trong lượt.
10. Hội thoại lưu trong SQLite, tối đa 200 hội thoại, mỗi cái 100 tin; quá thì bỏ cái cũ nhất đang rảnh. Đóng kết nối là hủy lượt, và phần trả lời dở vẫn được lưu. Lượt đang chạy lúc server dừng được đánh dấu `interrupted`.
11. LLM của Hỏi wiki do Admin chọn riêng.

### Chart

12. Trang nhúng chart bằng khối `trading-chart` trỏ tới file `.chart.json` trong vault, do tool `chart_write` tạo. Nến được tổng hợp tất định từ các điểm xoay.

## Chưa có trong code

Khối `trading-chart` mang thẳng spec, cùng tool `chart_preview` và endpoint vẽ không trạng thái. Nếu làm, spec phải mang phiên bản của bộ tổng hợp để chart cũ không đổi hình.

## Lựa chọn đã loại

- Lưu trang trong SQLite: khó sửa bằng công cụ ngoài và khó sao lưu bằng Git.
- Để trình duyệt giữ hội thoại: tải lại trang là mất câu trả lời.

## Hệ quả

- Sửa file bằng tay được, và index đuổi theo sau.
- Bản gốc nhị phân lớn cần sao lưu riêng, Git không thay được.
