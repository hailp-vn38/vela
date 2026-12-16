# Tối ưu wiki cho vault lớn

Đề xuất nâng cấp cách đọc, nạp và tìm kiếm của wiki khi vault có hàng nghìn file trở lên. Áp dụng cho crate `wiki`, cho Knowledge MCP và auto-flow trong `vela-server`, cho binary `wiki-mcp`, và cho trang Knowledge trên admin-web.

Trạng thái: đã triển khai các ticket 01–10 và 12. Ticket 11 vẫn chờ ngưỡng 100 nghìn chunk.

## Hiện trạng

### Đã có cache: SQLite index

`.wiki/wiki.sqlite` chứa các bảng `documents`, `documents_fts`, `content_chunks`, `chunk_vectors` và `document_metadata`.

- `Index::sync()` ([index/sync.rs](../../crates/wiki/src/index/sync.rs)) so `(mtime, size)` của từng file với bảng `documents`. Chỉ file nào khác mới được đọc lại; nếu hash nội dung không đổi thì chỉ cập nhật `mtime`.
- Ghi qua `Vault` thì change hook gọi `reindex_paths` cho đúng các path vừa đổi ([wiki.rs](../../crates/wiki/src/wiki.rs)).
- `embed_pending()` chỉ embed chunk chưa có vector.
- `documents.raw_body` đã lưu body (phần sau frontmatter) của từng trang.
- `wiki/index.md` và `wiki/log.md` không có trong index (`is_system_page` trong [index/store.rs](../../crates/wiki/src/index/store.rs)).
- `Wiki` mở ở chế độ chỉ đọc thì dựng index trong file tạm, nên mỗi lần mở là sync, tức đọc toàn vault ([index/mod.rs](../../crates/wiki/src/index/mod.rs)).

Tìm kiếm lexical (FTS5 có `LIMIT`) đã nhanh. Tìm kiếm vector ([search/vector.rs](../../crates/wiki/src/search/vector.rs)) quét mọi chunk bằng `vec_cosine_sim` rồi sắp xếp, không có ANN index.

### Không có cache: quét lại mỗi lần gọi

| Chỗ gọi | Mỗi lần gọi làm gì |
|---|---|
| `Corpus::load` ([corpus.rs](../../crates/wiki/src/corpus.rs)) | Duyệt cây thư mục, **đọc và parse markdown của mọi file** |
| `Graph::{data, backlinks, outgoing, orphans, resolve_wikilink}` | Gọi `Corpus::load`, rồi dựng lại toàn bộ cạnh |
| `maintain`: `status`, `lint`, `index_md::sync`, `ingest_state`; `tools/read/info` | Gọi `Corpus::load` |
| `Files::tree` ([vault/tree.rs](../../crates/wiki/src/vault/tree.rs)) | `read_dir` đệ quy toàn bộ vault |
| `list_items` ([pages.rs](../../crates/vela-server/src/app/admin/knowledge/pages.rs)) | Duyệt `tree()` toàn vault và sắp xếp mọi path, rồi mới đọc (lười) `limit` file đầu |
| Graph chế độ `query` ([graph.rs](../../crates/vela-server/src/app/admin/knowledge/graph.rs)) | Dựng graph toàn vault rồi mới cắt còn 60 node |
| `/knowledge/events` ([events.rs](../../crates/vela-server/src/app/admin/knowledge/events.rs)) | Mỗi kết nối SSE, cứ 1 giây lại `stat` toàn bộ `wiki/` và `sources/` |
| `knowledge-ui` | `refreshTree()` tải lại cả cây sau mỗi thao tác; không có virtual scrolling |

Ngoài ra, `Index::sync()` dò file đã bị xoá bằng `stored.keys()` × `on_disk.iter().any(...)`, độ phức tạp O(n²).

Điểm nghẽn chính là `Corpus::load`. Agent gọi `backlinks`, `resolve_wikilink`, `wiki_status`, `wiki_lint`; auto-flow chạy ingest hàng loạt. Với vault khoảng 5.000 file, mỗi lần gọi như vậy là đọc và parse hàng chục MB.

Điểm nghẽn thứ hai nằm ở CPU, trong `lint`: bước tìm unlinked mention ([maintain/lint.rs](../../crates/wiki/src/maintain/lint.rs)) chạy `contains_whole_word` trên body của mọi trang wiki với mọi entity/concept, độ phức tạp O(trang × entity). Bỏ việc đọc file không giải quyết được điểm này.

### `Corpus` đang dùng gì từ trang

Ngoài path, `scoped` và `mtime_ms`, các nơi dùng `Corpus` còn đọc từ `Doc.parsed`:

| Dữ liệu | Nơi dùng |
|---|---|
| `title`, `tags`, `links` (đủ 6 trường của `ExtractedLink`: `raw_target`, `target_path_spec`, `target_heading`, `display_alias`, `link_type`, `line_number`) | `graph/data.rs`, `lint`, `index_md`, `topics` |
| `frontmatter.aliases` | `graph/resolve.rs` (resolve wikilink theo alias) |
| Toàn bộ frontmatter (`json_map`), khoá tuỳ ý | `tools/read/info` (thống kê mọi khoá), `index_md` (`summary`, `updated_at`), `topics` (`domain`, `topic`), `ingest_state` (`sources_by_frontmatter`), `category`, `source_file` |
| `frontmatter.tags` | `topics` |
| `raw_yaml` | `topics` |
| `frontmatter.body` | `lint` (từng dòng, và unlinked mention trên mọi trang), `topics` |

`category()` và `is_system()` suy ra từ frontmatter và path. `category` và `source_file` của frontmatter không phải giá trị thô trong `json_map`: parser `trim`, fallback từ `source` sang mảng `sources`/`source_files` và làm sạch wikilink ([markdown/frontmatter.rs](../../crates/wiki/src/markdown/frontmatter.rs)); khi đọc từ DB phải dùng lại đúng hàm đó. `graph/data.rs` và `lint` có nhánh riêng cho trang hệ thống (`index.md`, `log.md`).

## Hướng đề xuất

Dùng SQLite index làm nguồn chung cho mọi dữ liệu suy ra từ file (metadata, link, cạnh graph). Chỉ đọc file khi thật sự cần nội dung trang.

### Giai đoạn 1: link và frontmatter vào SQLite

1. Thêm bảng `document_links(document_id, raw_target, target_path_spec, target_heading, display_alias, link_type, line_number)`. Ghi trong `upsert_document`, vì lúc đó đã có `parsed.links`. Xoá cùng lúc với `remove_document`.
2. Thêm vào `documents` cột `frontmatter_json` (toàn bộ frontmatter dạng JSON) và `raw_yaml`, và lưu `tags`. Không tách từng khoá thành cột: các nơi dùng đọc khoá tuỳ ý (bảng ở trên). `scoped` suy ra từ path; `document_metadata` không thay được `frontmatter_json`: bảng này chỉ lưu `qmd_metadata` (giá trị scalar hoặc mảng cùng kiểu) và giá trị đã lowercase, nên mất khoá lồng nhau và chữ hoa mà `info`, `index_md`, `topics` cần.
3. Đưa `wiki/index.md` và `wiki/log.md` vào `documents` (cùng link và frontmatter), nhưng không đưa vào FTS, chunk và vector. Nhờ đó `is_system()` và các nhánh riêng cho trang hệ thống vẫn chạy như cũ. Lệnh đặt lại `needs_embedding = 1` khi đổi embedder ([index/embedding.rs](../../crates/wiki/src/index/embedding.rs)) phải bỏ qua trang hệ thống.
4. `Corpus::load` đọc từ DB bằng truy vấn, không đọc hay parse file. Body lấy từ `documents.raw_body` và chỉ nạp cho nơi cần (`lint`, `topics`). Resolve wikilink và dựng cạnh vẫn chạy trong bộ nhớ, trên dữ liệu nhỏ (path, tên, alias, link). `Index` tới `Corpus::load` qua `Files`: `Wiki::files()` là chỗ duy nhất tạo `Files`, nên `Files` giữ thêm `&Index` là đủ cho `Graph`, `Maintain`, `info` và `index_md::sync` (gọi từ `Files::after_change`).
5. Trước khi đọc corpus, chạy `Index::sync()`. Nhờ đó thay đổi từ ngoài (Git sync, Obsidian sửa trực tiếp) vẫn được thấy; khi không có gì đổi, sync chỉ tốn chi phí `stat`. `sync()` đã duyệt và `stat` cây thư mục trước khi lấy mutex của connection; trong mutex chỉ có đọc các file đã đổi và ghi DB.
6. Sửa vòng O(n²) trong `Index::sync` bằng `HashSet`.
7. Tăng phiên bản schema để index cũ được dựng lại một lần.

Unlinked mention trong `lint` không được giai đoạn này giải quyết. Hướng xử lý: mỗi entity/concept chạy một truy vấn FTS5 tìm tên hoặc stem, rồi kiểm tra whole-word trên các trang trúng, thay cho việc quét mọi body.

Kiểm chứng: test cho `Graph` và `Maintain` hiện có phải pass trước và sau; thêm test rằng corpus phản ánh một file sửa từ ngoài vault, và rằng `index.md`/`log.md` vẫn có trong corpus nhưng không có trong kết quả tìm kiếm.

### Giai đoạn 2: cache graph trong bộ nhớ (chỉ khi đo thấy cần)

Sau giai đoạn 1, dựng graph chỉ còn là xử lý path, tên và link trong bộ nhớ, có thể đã đủ nhanh. Đo lại rồi mới làm giai đoạn này.

- Số thế hệ (generation) lưu **trong DB**, ví dụ một khoá trong bảng `meta`, tăng trong cùng transaction với mỗi upsert hoặc remove.
- `Graph` giữ `Arc<GraphData>` kèm thế hệ lúc dựng. Khi thế hệ chưa đổi, `backlinks`, `outgoing`, `resolve_wikilink`, `data` trả kết quả ngay.
- Trước khi dùng cache: chạy `sync()`, rồi đọc thế hệ từ DB và so.

Số thế hệ không được chỉ giữ trong RAM của từng process. `wiki-mcp` và server dùng chung `wiki.sqlite`: khi `wiki-mcp` ghi file, nó cập nhật luôn dòng trong DB, gồm cả `mtime` và `size`. Khi đó `sync()` bên server thấy không có gì khác, không upsert, nên bộ đếm trong RAM của server không tăng và cache cũ vẫn được dùng. Change hook cũng không giúp được, vì hook của process này không chạy khi process kia ghi.

Phương án không chọn: chỉ cache `Corpus` trong RAM và xoá cache qua change hook. Cách này bỏ sót thay đổi từ Git sync hay Obsidian, mỗi lần restart phải nạp lại toàn vault, và tốn RAM theo kích thước vault.

### Giai đoạn 3: đọc và hiển thị (chỉ admin)

- `list_items`: lấy path từ bảng `documents` (`ORDER BY rel_path LIMIT`) thay cho duyệt `tree()` toàn vault. Khác biệt có chủ ý: file đuôi `.MD`/`.Md` không còn trong danh sách, giống graph và tìm kiếm (index chỉ nhận `.md` chữ thường). Graph chế độ `query`: sau giai đoạn 1–2 graph đã rẻ, chỉ cần đo lại trước khi đổi.
- `/knowledge/events`: một vòng kiểm tra chung (cùng cách `snapshot` hiện nay) cho mọi kết nối, phát qua `broadcast`, thay cho việc mỗi kết nối poll toàn bộ thư mục mỗi giây. Không dùng `notify`: tránh thêm dependency và khác biệt event file giữa macOS, Linux và bind mount trong Docker. Giữ event `ready` và `sync_status`.
- `knowledge-ui`: virtual scrolling cho cây; cập nhật cây theo các path trong event thay vì `refreshTree()` toàn bộ. Handler event hiện còn nạp lại health, graph và trang đang mở cho mọi event; các phần này cũng chỉ nạp khi path liên quan, hoặc gộp lại. Thao tác của người dùng đã phát event `changed` kèm path, nên dựa vào event đó thay cho `refreshTree()` sau từng thao tác.

### Giai đoạn 4: tìm kiếm vector (chỉ khi cần)

Brute-force vẫn ổn ở mức vài chục nghìn chunk. Khi vượt khoảng 100 nghìn chunk:

- lọc ứng viên bằng FTS hoặc metadata trước rồi mới tính cosine; hoặc
- dùng extension như `sqlite-vec` để có ANN index và lượng tử hoá vector.

Làm sớm hơn mức này chỉ thêm độ phức tạp.

## Phạm vi ảnh hưởng

Knowledge MCP trong server, auto-flow và trang admin dùng chung một instance `Wiki` (`open_shared_wiki` trong [state.rs](../../crates/vela-server/src/app/state.rs)). Binary `wiki-mcp` tự mở `Wiki` trong process riêng nhưng dùng chung file `wiki.sqlite`.

| Giai đoạn | Admin UI | MCP trong server | Auto-flow | `wiki-mcp` |
|---|---|---|---|---|
| 1. Link và frontmatter vào SQLite | ✅ | ✅ | ✅ | ✅ |
| 2. Cache graph trong RAM | ✅ | ✅ | ✅ | ✅ (cache riêng mỗi process) |
| 3. Events, `list_items`, giao diện | ✅ | — | — | — |
| 4. Tìm kiếm vector | ✅ | ✅ | ✅ | ✅ |

Lợi nhiều nhất là các tool graph và maintain mà agent gọi, và ingest hàng loạt của auto-flow.

Giới hạn đã biết: `Wiki` mở ở chế độ chỉ đọc vẫn đọc toàn vault mỗi lần mở, vì index nằm trong file tạm. Các giai đoạn trên không đổi điều này.

## Thứ tự đề xuất

1. Giai đoạn 1 (kèm sửa O(n²) và unlinked mention): bỏ việc đọc toàn vault ở mọi nơi gọi `Corpus::load`.
2. Giai đoạn 2: chỉ khi đo sau giai đoạn 1 thấy dựng graph vẫn chậm.
3. Giai đoạn 3: khi trang admin chậm rõ với vault lớn.
4. Giai đoạn 4: khi số chunk vượt khoảng 100 nghìn.

Trước giai đoạn 1, nên đo thời gian `graph().data`, `maintain().status()`, `maintain().lint()` và `Index::sync()` trên một vault mẫu khoảng 5.000 file, để có mốc so sánh. Đo lại các mục này sau giai đoạn 1.

## Số đo

### Trước giai đoạn 1

- Máy: MacBook Pro, Apple M1 Pro, 16 GB RAM, macOS 27.0 (arm64).
- Vault mẫu: 5.000 file Markdown — 500 nguồn, 250 entity, 250 concept, 1.500 trang tóm tắt nguồn và 2.500 synthesis.
- Lệnh: `WIKI_SCALE_BENCH=1 scripts/agent-test.sh targeted wiki_scale_benchmark wiki`.

| Thao tác | Trước giai đoạn 1 | Sau ticket 04, trước FTS | Sau giai đoạn 1 (ticket 06) | Sau ticket 07 | Sau ticket 12 | Ghi index theo lô |
|---|---:|---:|---:|---:|---:|---:|
| `Wiki::open` lần đầu | 1.802 s | 1.743 s | 1.799 s | 2.057 s | 2.135 s | 0.736 s |
| `Wiki::open` lần hai, index không đổi | 0.101 s | 0.025 s | 0.024 s | 0.025 s | 0.026 s | 0.027 s |
| `graph().data` cold | 1.422 s | 1.072 s | 1.085 s | 1.166 s | 0.086 s | 0.082 s |
| `graph().data` cache-hit | — | — | — | 0.026 s | 0.027 s | 0.026 s |
| `graph().backlinks` cold | 1.369 s | 1.063 s | 1.078 s | 1.291 s | 0.084 s | 0.083 s |
| `graph().backlinks` cache-hit | — | — | — | 0.025 s | 0.026 s | 0.026 s |
| `maintain().status()` | 0.365 s | 0.054 s | 0.055 s | 0.056 s | 0.057 s | 0.058 s |
| `maintain().lint()` | 3.358 s | 2.955 s | 1.227 s | 1.216 s | 0.220 s | 0.206 s |

Sau giai đoạn 1, graph cold mất khoảng 1.08 s. Sau ticket 07, cache-hit còn khoảng 0.025 s cho `data` và `backlinks`. Cold `backlinks` đo 1.291 s vì lần đầu cũng dựng đủ `GraphData`; mốc này gồm chi phí tạo node degrees cho cache. `maintain().lint()` là 1.216 s, gần mốc 1.227 s sau giai đoạn 1. Benchmark dùng fixture 5.000 file trên macOS/aarch64; backlinks cold/cache-hit được đo trên một `Wiki`, sau đó mở `Wiki` mới để đo data cold/cache-hit.

Sau ticket 12, `Resolver` ([resolve.rs](../../crates/wiki/src/graph/resolve.rs)) tra ứng viên qua bảng băm theo tên file, stem và alias viết thường, thay cho quét toàn bộ tài liệu ở mỗi liên kết (5.000 liên kết × 5.000 trang). Graph cold và backlinks cold còn khoảng 0.085 s; `lint` dựng cạnh bằng cùng resolver nên còn 0.220 s. Thứ tự ưu tiên khi nhiều trang cùng khớp giữ nguyên, có test riêng trong `resolve_tests.rs`.

Cột "Ghi index theo lô": `Index::sync` và `reindex_paths` ghi 256 file trong một transaction `IMMEDIATE` ([sync.rs](../../crates/wiki/src/index/sync.rs)), thay cho một transaction (và một lần commit) cho mỗi file. Đánh index lần đầu 5.000 file giảm từ 2.135 s xuống 0.736 s; phần còn lại chủ yếu là parse và chia chunk. Một tiến trình khác muốn ghi (ví dụ `wiki-mcp`) chờ tối đa một lô. Nếu một file lỗi giữa chừng, cả lô đó rollback và lần `sync` sau làm lại.

### Admin graph chế độ `scope=query`

Đo trực tiếp endpoint bằng `WIKI_SCALE_BENCH=1 scripts/agent-test.sh run -- bash -o pipefail -c 'cargo test --quiet -p vela-server --lib knowledge_graph_query_scale_benchmark -- --nocapture | tee /tmp/wiki-scale-query-benchmark.log'`. Fixture gồm 5.000 trang wiki có liên kết vòng; phép đo tính cả hybrid search, tạo response và serialize JSON. Build test (debug).

Mốc 3.347 s đo sau ticket 07 gộp cả việc server đánh index 5.000 file mới: benchmark dựng index trước bằng một `Wiki` thứ hai trên cùng root, nhưng `Wiki` đó là reader nên ghi vào index tạm. Từ ticket 12, benchmark dựng index qua `GET /knowledge/index` của chính server (đồng bộ index và chạy lint, không chạm graph cache), rồi mới đo graph.

| Thao tác | Trước ticket 12 | Sau ticket 12 |
|---|---:|---:|
| `GET /knowledge/index` (đồng bộ 5.000 file mới và lint) | 3.278 s | 2.173 s |
| Request đầu, graph cache lạnh | 1.161 s | 0.105 s |
| Request kế tiếp, graph cache nóng | 0.045 s | 0.049 s |

Hai cột đo cùng benchmark đã sửa, cùng máy. Phần còn lại của đường cold là đồng bộ index khi nhiều file đổi trên đĩa (ví dụ sau Git sync); chi phí này thuộc `Index::sync`, không thuộc graph.
