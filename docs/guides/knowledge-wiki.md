# Knowledge Wiki

Knowledge Wiki là kho tri thức Markdown do LLM xây dựng và duy trì, theo mô hình [LLM Wiki](../llm-wiki.md): thay vì truy xuất đoạn thô mỗi lần hỏi, agent **biên soạn một wiki bền vững, liên kết chéo** từ nguồn bạn đưa vào. Bạn lo nguồn và câu hỏi; agent lo tóm tắt, liên kết, lập chỉ mục.

> **Hiện trạng tài liệu:** `docs/knowledge/*-v3*.md` mô tả nhánh Knowledge V3 cũ (plugin, `knowledge_index.db`, Review Queue riêng) và đã đánh dấu lỗi thời. Runtime hiện hành theo [ADR 0127](../adr/0127-orchestrator-flow-task-and-wiki-runtime.md): `llm-wiki-rs` (`WikiEngine`) sở hữu vault và index dẫn xuất. Hướng dẫn này theo runtime hiện hành.

## 1. Mô hình ba lớp

| Lớp | Vai trò | Ai ghi |
| --- | --- | --- |
| **Sources** (`sources/`) | Nguồn thô bất biến: bài viết, tài liệu, transcript | Bạn / flow thu thập |
| **Wiki** (`wiki/`) | Trang tóm tắt, thực thể, khái niệm, tổng hợp, `index.md`, nhật ký | Agent (`wiki_root`) |
| **Schema** | Quy ước: `SKILL.md` của Wiki (`wiki-page-format`, `wiki-taxonomy`, `wiki-ingest`...) | Bạn và agent cùng tinh chỉnh |

Wiki khác [Memory](memory.md): Wiki là tri thức chung của deployment; Memory là sự kiện riêng theo Device, hai vault tách biệt ([ADR 0119](../adr/0119-memory-wiki-separated-ownership.md)).

## 2. Bật Wiki

Bật *Knowledge Wiki* ở **Hệ thống → Cài đặt hệ thống**, rồi khởi động lại server. Đường dẫn ở lại file:

```toml
[wiki]
vault_dir = "data/wiki-vault"
template  = "research"
```

Khi Orchestrator bật, runtime cũng mở WikiEngine để phục vụ toolkit. Sau khi bật, Studio có trang **Knowledge**; Admin API ở nhóm `/api/admin/knowledge/*` ([admin-api](../reference/admin-api.md#10-knowledge-wiki-và-memory)).

## 3. Vòng đời nội dung

1. **Đưa nguồn vào** `sources/`: tải lên từ Studio (`raw/files`, `raw/batch`, `raw/import-source`), hoặc thu thập tự động ([web-crawl](web-crawl.md), [Flow 17](../flows/17-batch-source-collection.md): playlist, nhiều URL).
2. **Wiki Auto-Flow** (`wiki_root`) phát hiện Markdown mới trong `sources/`, biên soạn sang `wiki/`, cập nhật tổng hợp và chạy lint. Quy trình do các skill điều khiển: `wiki-ingest` (đọc trọn nguồn, lập inventory, mỗi chi tiết có "nhà" ở trang thực thể/khái niệm), `wiki-page-format`, `wiki-taxonomy`, `wiki-synthesis-filing`, `wiki-lint`.
3. **Review**: `wiki_reviewer` đối chiếu trang với từng nguồn vừa ingest, `wiki_ingestor` tự sửa một lần. Vẫn còn lỗi thì có thông báo; xử lý ở trang Cài đặt wiki hoặc qua `GET /knowledge/reviews`, `POST …/{approve,reject}`. Tắt agent `wiki_reviewer` để bỏ bước này; nguồn bị cách ly: `GET /knowledge/quarantined-sources`, `POST …/release`.
4. **Hỏi đáp**: Wiki Chat, truy vấn thông thường, hoặc Voice (mục 6).
5. **Lưu câu trả lời tốt** trở lại wiki (`wiki-synthesis-filing`) để tri thức tích lũy.

Bạn cũng có thể tạo/sửa trang tay trong Studio (`/knowledge/pages`, publish, move); chỉnh sửa dùng kiểm soát phiên bản (revision) tránh ghi đè.

## 4. Wiki Chat

Hỏi Wiki trong Studio, trả lời có trích dẫn và **Answer Graph** (đồ thị bằng chứng). Chỉ đọc, một request SSE có giới hạn, hủy khi đóng kết nối.

1. Chọn LLM cho Wiki Chat: `PUT /background/settings` đặt `wiki_chat_llm_provider` (phải có năng lực Chat và hỗ trợ tool). Chưa đặt thì Wiki Chat chưa cấu hình.
2. `POST /knowledge/ask` (SSE) với `{conversation_id?, question, pinned_paths?}`.
3. Hội thoại được lưu bền trong SQLite (tối đa 200 hội thoại, 100 tin nhắn; xóa cũ nhất khi đầy); server đọc lịch sử từ DB chứ không tin lịch sử do trình duyệt gửi. Mỗi lượt đang chạy được ghi `running`, restart đánh dấu `interrupted`. Xóa: `DELETE /knowledge/conversations/{id}`.
4. Log và payload lỗi không chứa nội dung câu hỏi/đáp, nhưng DB có: bảo vệ như dữ liệu nhạy cảm. Hội thoại **không** có trong Backup Bundle di động; Full SQLite snapshot có.

Chi tiết: [knowledge-wiki-chat](../api/knowledge-wiki-chat.md), [ADR 0138](../adr/0138-admin-read-only-wiki-chat-and-answer-graph.md), [ADR 0139](../adr/0139-durable-wiki-conversations.md).

## 5. Đồ thị và liên kết

Wikilinks là **nguồn duy nhất** của cạnh trong đồ thị ([ADR 0124](../adr/0124-wiki-wikilinks-graph-projection.md)). `GET /knowledge/graph` hỗ trợ phạm vi Global, Local và Query (`?scope=query&q=…`: tìm trang liên quan cộng một bước Wikilink, loại trang hệ thống). Studio có Reading/Compose/Graph, backlinks, link treo. Vault tương thích Obsidian: mở thư mục `vault_dir` bằng Obsidian hoặc dùng [plugin Obsidian](../obsidian-plugin/README.md). Chart nhúng: [trading-chart-inline-spec-design](../knowledge/trading-chart-inline-spec-design.md).

## 6. Dùng Wiki từ giọng nói và agent ngoài

- **Voice:** phiên có sẵn hai builtin chỉ đọc `server_wiki_search` và `server_wiki_read`; **ghi Wiki luôn đi qua Task**.
- **Knowledge MCP** cho client agent (Claude Desktop/Code, Cursor...):
  ```toml
  [wiki.mcp]
  enabled     = true
  path        = "/mcp/knowledge"
  allow_write = true
  token       = "…"        # hoặc read_token / write_token riêng
  ```
  Xác thực `Authorization: Bearer <token>` hoặc `X-API-Key`; không dùng Admin token. Token quản lý qua `/system-mcp/knowledge/tokens`. Có kit cho agent ở [client-agent-wiki-kit](../knowledge/client-agent-wiki-kit/). Xem thêm [mcp.md](mcp.md).

## 7. Đồng bộ git

Sao lưu và đồng bộ vault bằng git:

```toml
[wiki.sync]
enabled    = true
remote_url = "git@github.com:<owner>/<repo>.git"
branch     = "main"
ssh_key_path     = "docker/wiki-deploy-key"
known_hosts_path = "docker/github-known-hosts"
interval_min = 5
debounce_sec = 30
max_file_mb  = 50
```

- Dùng deploy key riêng cho repo ([wiki-git-sync-deploy-key](../knowledge/wiki-git-sync-deploy-key.md)); giữ file khóa quyền `600`.
- `GET /knowledge/sync` xem trạng thái (`idle`, `ahead`, `behind`); `POST /knowledge/sync` chạy một lần (409 `sync_in_progress` nếu đang chạy, `sync_disabled` nếu tắt); SSE `sync_status` trong `/knowledge/events`. Lỗi git trả mã `sync_*`, không lộ stderr.
- Chi tiết: [knowledge-git-sync](../api/knowledge-git-sync.md).

## 8. Index và phục hồi

Index tìm kiếm là dẫn xuất, dựng lại được: `GET /knowledge/index` (tình trạng), `POST /knowledge/index/rebuild`. Backup nội dung bằng sao chép `vault_dir` hoặc git sync; System Backup **không** gồm vault ([backup](../operations/backup-restore-upgrade.md)).

## 9. Giới hạn và lưu ý

- Wiki Auto-Flow cần Orchestrator bật và LLM hoạt động; mỗi nguồn có thể chạm 10–15 trang, có chi phí token.
- Nội dung nguồn do bên ngoài cung cấp có thể chứa chỉ dẫn độc hại; skill `web-fetch-policy` ràng buộc việc tải URL (cần URL nguyên văn, không đoán URL).
- Ghi qua Knowledge MCP bị cổng ghi kiểm soát; chỉ cấp `write_token` cho client tin cậy.
- Bản dựng nhanh lại index không khôi phục nội dung đã mất: cần backup vault.

## 10. Sự cố

| Triệu chứng | Xử lý |
| --- | --- |
| Trang Knowledge trống | Knowledge Wiki đã bật chưa; `vault_dir` quyền ghi |
| Auto-Flow không chạy | Orchestrator, LLM, skill hợp lệ ([jobs-and-skills](jobs-and-skills.md)) |
| Tìm kiếm cũ | `POST /knowledge/index/rebuild` |
| Sync lỗi | Deploy key, known_hosts, `remote_url`, nhánh; xem mã `sync_*` |
| Wiki Chat báo chưa cấu hình | Đặt `wiki_chat_llm_provider` |
