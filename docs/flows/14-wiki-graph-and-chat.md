# Graph của Wiki và Hỏi wiki

Tab Graph trong trang Knowledge có ba phạm vi đồ thị và một khung hỏi đáp. Quyết định: [ADR 0196](../adr/0196-wiki-storage-search-and-chat.md). Contract HTTP và SSE: [knowledge-wiki-chat](../api/knowledge-wiki-chat.md).

## Boundary

- **Vào:** `GET /api/admin/knowledge/graph` (Global, Local, `scope=query`), `POST /api/admin/knowledge/ask`.
- **Ra:** nút, cạnh, liên kết treo; với hỏi đáp là luồng SSE gồm tool, đồ thị, câu trả lời và trích dẫn.
- **Không gồm:** ghi Wiki. Ghi đi qua Task hoặc thao tác sửa trang của Admin.

## Sequence

```mermaid
flowchart TD
  A[Admin mở tab Graph] --> B{Chế độ}
  B -->|Global, Local| C[Đồ thị từ Wikilink trong vault]
  B -->|Query| D[Tìm Wiki và Sources, thêm một bước Wikilink]
  B -->|Hỏi wiki| E[POST knowledge/ask]
  E --> F[Kiểm đầu vào, provider, chỗ trống]
  F --> G[LLM stream: chữ hoặc gọi tool]
  G --> H{Tool nằm trong danh sách đọc?}
  H -->|Không| I[tool_not_allowed, không chạy]
  H -->|Có| J[Đọc qua crate wiki, ghi bằng chứng]
  J --> K[Cắt kết quả rồi trả cho LLM]
  J --> L[SSE graph: ảnh chụp đồ thị mới]
  K --> G
  G --> M[Đối chiếu Wikilink với bằng chứng]
  M --> N[Đồ thị cuối, lưu hội thoại, done]
  E --> O[Đóng kết nối hoặc bấm Dừng]
  O --> P[Hủy lượt và stream của provider]
```

## Invariants

- Cạnh chỉ đến từ Wikilink trong Markdown. Model không thêm được nút hay cạnh.
- Tool cho phép: `wiki_query`, `wiki_get`, `wiki_multi_get`. Danh sách nằm trong code; skill `wiki-chat` không nới được.
- Mỗi lượt tối đa 6 vòng tool, 90 giây, 15 giây mỗi tool; kết quả tool cắt ở 12.000 ký tự. Đồ thị câu trả lời tối đa 60 nút.
- Bằng chứng được ghi trước khi cắt kết quả. Wikilink ngoài bằng chứng chỉ là chữ, không thành trích dẫn.
- Kết quả tool là dữ liệu không tin cậy, không phải chỉ dẫn.
- Lịch sử prompt lấy từ hội thoại đã lưu, không lấy từ trình duyệt.
- Chưa chọn LLM thì trả `wiki_chat_not_configured`, không tự chọn provider khác.

## Obsidian

Vault mở được bằng Obsidian. Có thể sửa file từ ngoài: index đuổi theo sau. Index nằm ở `<vault>/.wiki/wiki.sqlite` và dựng lại được.

## Test contract

- `crates/vela-server/src/services/wiki_chat/`: tool đọc, trích dẫn, đồ thị câu trả lời, giới hạn lượt.
- `crates/vela-server/src/app/admin/knowledge/tests.rs`: route và auth.
- `crates/wiki/`: tìm kiếm, Wikilink, index.

Chất lượng câu trả lời với provider và vault thật là phép thử tay riêng.
