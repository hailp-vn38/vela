Hàng đợi source đã hết. Tổng hợp và dọn `wiki/`.

Trạng thái hiện tại:
- `unsynthesized_topics`: {{topics}}
- `broken_links`: {{broken_links}}
- `orphan_wiki_pages`: {{orphans}}

Việc cần làm:
1. Với mỗi chủ đề trong `unsynthesized_topics`: tạo trang tổng hợp `wiki/syntheses/<domain>/<topic-slug>-synthesis.md` và gắn link hai chiều từ các trang `wiki/sources/<domain>/<topic>/...`.
2. Sửa toàn bộ `broken_links` và `orphan_wiki_pages`, rồi chạy `wiki_lint` cho tới khi `is_healthy: true`.

Không ingest source mới. Báo rõ phần nào không sửa được.
