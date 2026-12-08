# 01 — PoC lấy Markdown từ Lightpanda qua CDP

Status: resolved
Type: prototype
Blocked by: —

## Việc cần làm

Lightpanda 1.0.7 chạy ở `ws://192.168.1.181:9222/`. Mã nguồn nhánh main có domain CDP `LP` (xem mục 6 của [thiết kế](../../../docs/news-design.md#6-lightpanda)). Viết script thử ngoài workspace (trong `.scratch/news/poc/`):

1. `Target.createTarget` → `Page.navigate` tới 3–5 bài thật (một báo Việt, một báo quốc tế, một trang nặng JS) → chờ `Page.loadEventFired`.
2. Xác nhận bản 1.0.7 có `LP.getMarkdown`, `LP.dump { format: "markdown", selector }`, `LP.getPageStatus`, `LP.configureLoading`.
3. So chất lượng Markdown giữa `LP.dump` với selector `article`/`main` và `LP.getMarkdown` cả trang (menu, quảng cáo có bị lẫn không).
4. Thử `ConnectedBrowser` hiện có kết nối Lightpanda (dò khả năng có chấp nhận không).

## Kết quả cần ghi

Lệnh CDP dùng được, chất lượng Markdown từng trang, thứ tự selector nên dùng, và nếu 1.0.7 thiếu domain `LP` thì cần nâng phiên bản Lightpanda.

## Answer

Thử ngày 2026-12-08 trên Lightpanda **1.0.7** (`ws://192.168.1.181:9222/`), script CDP thô bằng Node.

- Có đủ `LP.version`, `LP.configureLoading`, `LP.getPageStatus`, `LP.dump`, `LP.getMarkdown`. Không cần nâng phiên bản.
- `LP.dump { format: "markdown", selector, maxBytes }` trả `{ format, content }`. Selector không khớp trả lỗi `-31998 InvalidParams`.
- `LP.getPageStatus` trả `httpStatus`, `jsErrors`, `skipped`, `failed`… (không có `botChallenge` khi trang bình thường).

| Trang | Tải | `article` | `main` | `getMarkdown` |
| --- | --- | --- | --- | --- |
| VnExpress (bài số hóa) | 0,5 s | 5,8 KB, sạch: tiêu đề, sapo, thân bài | 6,2 KB, lẫn nút chia sẻ | 11 KB, lẫn menu |
| The Verge | 1,5 s | 7,7 KB, đầu bài lẫn khối "Follow" chủ đề | 15 KB, nhiều khối thừa | — |
| BBC News | 4,8 s | 9,2 KB, sạch, có ảnh và chú thích | giống `article` | 28 KB, lẫn menu |

Kết luận: thứ tự `article` → `main` → `getMarkdown`; thêm `content_selector` tùy chọn theo nguồn cho trang như The Verge. Selector `[role=main]` không khớp trang nào nên bỏ.
