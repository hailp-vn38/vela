# 07: Cache graph trong RAM với số thế hệ lưu trong DB

Status: ready-for-agent
Blocked by: 06
Spec: ../spec.md (user stories 1, 4, 5)
Thiết kế: docs/knowledge/wiki-scale-optimization.md#giai-đoạn-2-cache-graph-trong-bộ-nhớ-chỉ-khi-đo-thấy-cần

Chỉ làm nếu ticket 06 kết luận là cần.

## Mục tiêu

`backlinks`, `outgoing`, `resolve_wikilink`, `data` không dựng lại graph khi vault không đổi, và vẫn đúng khi `wiki-mcp` và server cùng ghi vào một `wiki.sqlite`.

## Phạm vi

- Thêm khoá `generation` vào bảng `meta`, tăng trong cùng transaction với mỗi `upsert_document` và `remove_document`.
- `Wiki` giữ cache `Arc<GraphData>` kèm generation lúc dựng (dùng chung giữa các bản clone của `Wiki`).
- Mỗi lần dùng: chạy `Index::sync()`, đọc `generation` từ DB, so với cache. Chỉ số thế hệ đọc từ DB mới được dùng để quyết định, không dùng bộ đếm trong RAM.

## Tiêu chí xong

- [ ] Test: gọi `graph().data` hai lần khi vault không đổi → lần hai không dựng lại (kiểm qua một bộ đếm cho test).
- [ ] Test hai process: hai `Wiki` writer mở cùng một vault (hoặc một connection thứ hai ghi trực tiếp DB và file như `wiki-mcp`) → bên A ghi một trang thêm link, bên B gọi `backlinks` phải thấy link mới.
- [ ] Test: sửa file ngoài vault → cache bị bỏ.
- [ ] `scripts/agent-test.sh` cho `wiki` PASS.

## Comments

- Ticket 06 đo trên fixture 5.000 file sau giai đoạn 1: `graph().data` 1.085s, `graph().backlinks` 1.078s, `maintain().status()` 0.055s. Dựng graph vẫn chiếm khoảng 1.08s mỗi lần gọi; triển khai cache có kiểm tra generation trong DB để tránh dựng lại khi vault không đổi.
