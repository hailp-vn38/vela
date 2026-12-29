# 07: Cache graph trong RAM với số thế hệ lưu trong DB

Status: resolved
Blocked by: 06
Spec: ../spec.md (user stories 1, 4, 5)
Thiết kế: .scratch/wiki-scale-optimization/design.md#giai-đoạn-2-cache-graph-trong-bộ-nhớ-chỉ-khi-đo-thấy-cần

Chỉ làm nếu ticket 06 kết luận là cần.

## Mục tiêu

`backlinks`, `outgoing`, `resolve_wikilink`, `data` không dựng lại graph khi vault không đổi, và vẫn đúng khi `wiki-mcp` và server cùng ghi vào một `wiki.sqlite`.

## Phạm vi

- Thêm khoá `generation` vào bảng `meta`, tăng trong cùng transaction với mỗi `upsert_document` và `remove_document`.
- `Wiki` giữ cache `Arc<GraphData>` kèm generation lúc dựng (dùng chung giữa các bản clone của `Wiki`).
- Mỗi lần dùng: chạy `Index::sync()`, đọc `generation` từ DB, so với cache. Chỉ số thế hệ đọc từ DB mới được dùng để quyết định, không dùng bộ đếm trong RAM.

## Tiêu chí xong

- [x] Test: gọi `graph().data` hai lần khi vault không đổi → lần hai không dựng lại (kiểm qua một bộ đếm cho test, qua clone của `Wiki`).
- [x] Test writer thứ hai trên connection SQLite dùng chung DB cập nhật file/link → `backlinks` thấy link mới.
- [x] Test: sửa file ngoài vault → cache bị bỏ.
- [x] `scripts/agent-test.sh` cho `wiki` PASS.

## Comments

- Ticket 06 đo trên fixture 5.000 file sau giai đoạn 1: `graph().data` 1.085s, `graph().backlinks` 1.078s, `maintain().status()` 0.055s. Dựng graph vẫn chiếm khoảng 1.08s mỗi lần gọi; triển khai cache có kiểm tra generation trong DB để tránh dựng lại khi vault không đổi.
- Thêm `generation` vào `meta`; upsert và remove cập nhật thế hệ trong cùng transaction. Cache snapshot chia sẻ giữa các clone của `Wiki`, gồm `Arc<GraphData>` và metadata resolver, để cả `resolve_wikilink` cũng tránh nạp lại Corpus. Mỗi lần dùng cache chạy `Index::sync()` rồi so thế hệ đọc từ SQLite.
- Regression PASS: cache-hit qua `Wiki::clone`, resolver cache-hit và invalidation khi alias/file đổi ngoài vault, writer SQLite thứ hai làm thay đổi backlink, và generation tăng cùng upsert/remove. `scripts/agent-test.sh package wiki` PASS; `scripts/agent-test.sh run -- cargo fmt --all -- --check` PASS.
- Benchmark fixture 5.000 file trên macOS/aarch64: cold `graph_data` 1.166s, hit 0.026s; cold `backlinks` 1.291s, hit 0.025s; `maintain().status()` 0.056s, `maintain().lint()` 1.216s. Cold backlinks dựng đủ `GraphData`, gồm node degrees. Các mốc đã được ghi vào `.scratch/wiki-scale-optimization/design.md`.
- Review follow-up: `Corpus` reads the generation, documents and links in one SQLite read transaction, so another process writing between the queries cannot leave links to unseen documents. The graph is built outside the cache lock and cached at the generation it was read at; there is no rebuild loop.
