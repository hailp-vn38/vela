Ingest ĐÚNG MỘT source vào `wiki/`.

- Source: `{{source_path}}` (`source_rel_path` = `{{source_rel_path}}`).
- Chỉ xử lý source này. Không ingest source khác và không tạo trang tổng hợp: hệ thống chạy một Task `wiki_curator` riêng khi hàng đợi source đã hết.
{{note}}{{recent}}
Kết thúc bằng dòng `INGESTED: wiki/sources/{{source_rel_path}}`, danh sách trang đã tạo hoặc sửa và dòng `Coverage:`. Nếu không ingest được, nói rõ lý do.
