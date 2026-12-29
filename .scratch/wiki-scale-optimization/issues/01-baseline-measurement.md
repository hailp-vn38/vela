# 01: Đo mốc trên vault mẫu 5.000 file

Status: resolved
Spec: ../spec.md (user story 8)
Thiết kế: .scratch/wiki-scale-optimization/design.md#thứ-tự-đề-xuất

## Mục tiêu

Có số đo trước khi đổi code, để so với sau giai đoạn 1 và quyết định giai đoạn 2.

## Phạm vi

- Một test trong `crates/wiki/tests/` (chỉ dùng API công khai), chỉ chạy khi có biến môi trường `WIKI_SCALE_BENCH=1`, không có thì return ngay. Không dùng `#[ignore]`, vì `scripts/agent-test.sh` không có chế độ chạy test ignored. Test sinh vault tạm khoảng 5.000 file `.md`: trộn `sources/` và `wiki/` (entities, concepts, sources, syntheses), có frontmatter, wikilink giữa các trang, và vài trăm entity/concept để `lint` có việc làm.
- Đo và in ra (không assert thời gian): `Wiki::open` lần đầu, `Wiki::open` lần hai khi không có gì đổi (gần bằng chi phí `Index::sync`), `graph().data`, `graph().backlinks` cho một trang, `maintain().status()`, `maintain().lint()`.
- Ghi kết quả (máy, số file, thời gian) vào mục "Số đo" mới ở cuối `.scratch/wiki-scale-optimization/design.md`.

## Tiêu chí xong

- [x] Chạy được bằng `WIKI_SCALE_BENCH=1 scripts/agent-test.sh targeted <tên test> wiki`; không có biến môi trường thì test kết thúc ngay và PASS.
- [x] Tài liệu có bảng số đo mốc.

## Comments

- `scripts/agent-test.sh targeted wiki_scale_benchmark wiki` PASS khi tắt biến môi trường (test thoát trong 0.00s) và khi bật `WIKI_SCALE_BENCH=1`.
- Đã ghi số đo một lượt chạy trên vault mẫu 5.000 file ở mục `Số đo` trong tài liệu thiết kế.
