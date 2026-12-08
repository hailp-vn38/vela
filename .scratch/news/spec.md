# News

Status: ready-for-human

Thiết kế: [docs/news-design.md](../../docs/news-design.md). Quyết định: [ADR 0168](../../docs/adr/0168-news-crate-and-on-demand-article-detail.md).

## Mục tiêu

Page Tin tức trong admin web: tin từ nhiều nguồn RSS, tiêu đề tự dịch sang ngôn ngữ đã thiết lập, bấm vào bài xem Markdown chi tiết lấy qua Lightpanda (dịch nếu bật, cache 7 ngày). Có settings nguồn, chủ đề, giờ làm mới, ngôn ngữ đích, bật/tắt LLM, và nút làm mới ngay.

## Không thuộc mục tiêu

Gom cụm sự kiện, chấm điểm, bản tin TTS, HMI, binary MCP, crate `web-crawl`.

## Thứ tự

01 (xong) → 02 → (03, 04, 05, 06) → 07 → 08.

## Comments

- Tickets 01–07 resolved; ticket 08 implementation and automated gates are complete. The required real-Vela UI smoke remains for a human because no server is listening on `127.0.0.1:8000`; see ticket 08.
