# News

Status: ready-for-agent

Thiết kế: [docs/news-design.md](../../docs/news-design.md). Quyết định: [ADR 0168](../../docs/adr/0168-news-crate-and-on-demand-article-detail.md).

## Mục tiêu

Page Tin tức trong admin web: tin từ nhiều nguồn RSS, tiêu đề tự dịch sang ngôn ngữ đã thiết lập, bấm vào bài xem Markdown chi tiết lấy qua Lightpanda (dịch nếu bật, cache 7 ngày). Có settings nguồn, chủ đề, giờ làm mới, ngôn ngữ đích, bật/tắt LLM, và nút làm mới ngay.

## Không thuộc mục tiêu

Gom cụm sự kiện, chấm điểm, bản tin TTS, HMI, binary MCP, crate `web-crawl`.

## Thứ tự

01 (xong) → 02 → (03, 04, 05, 06) → 07 → 08.
