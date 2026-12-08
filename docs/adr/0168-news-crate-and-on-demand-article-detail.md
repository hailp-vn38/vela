# ADR 0168 — Crate `news` thuần, chi tiết bài lấy khi xem qua Lightpanda

Status: Accepted, 2026-12-08.
Keeps: [ADR 0158](0158-single-startup-sequence-and-side-effect-free-router.md) cho thứ tự khởi động và quyền sở hữu background task.

## Context

Cần một page tổng hợp tin tức từ nhiều nguồn RSS trong admin web, tiêu đề tự dịch, xem chi tiết bài dạng Markdown. Dịch toàn văn mọi bài theo lịch tốn LLM cho những bài không ai đọc, và lưu toàn văn lâu dài vượt quyền sử dụng của nguồn tin.

## Decision

1. Đặt thu thập RSS, lưu trữ, lượt thu thập, vòng lịch, dịch và cache chi tiết trong crate thuần `crates/news`, theo mẫu `wiki`. Crate có database SQLite riêng (`news.sqlite`, rusqlite), không nằm trong database của vela. Crate khai báo hai port `PageSource` và `Llm`; `vela-server` cài đặt chúng, tạo task chạy vòng lịch của crate (`run_schedule`) và cung cấp REST. Chạy trong process vela, chưa có binary MCP.
2. Lượt thu thập chạy lần lượt từng nguồn theo giờ cấu hình (mặc định hai lần mỗi ngày) và khi bấm làm mới; chỉ dịch **tiêu đề**, theo lô.
3. Nội dung chi tiết chỉ lấy khi người dùng mở bài: Lightpanda qua `crate::browser` role `News` xuất Markdown, LLM dịch nếu cần, cache 7 ngày.
4. Không có LLM thì hiển thị bản gốc. Không dùng crate `web-crawl`.

Chi tiết nằm trong [thiết kế News](../news-design.md).

## Consequences

- Chi phí LLM theo lịch chỉ là dịch tiêu đề; dịch toàn văn chỉ xảy ra cho bài được đọc.
- Lần mở bài đầu tiên chậm vài giây; page phải có trạng thái đang tải.
- Thêm một role vào `crate::browser`; Lightpanda là endpoint CDP ngoài, cấu hình trong `config.toml`.
- Vòng lịch là nơi duy nhất chạy một lượt thu thập; bấm làm mới khi đang có lượt chạy thì gộp vào lượt đó, nên không có hai lượt song song.
- Backup/import theo [ADR 0131](0131-database-backup-export-and-transactional-import.md) không bao gồm tin tức. Bài viết thu thập lại được; nguồn và settings mất khi mất file `news.sqlite`.
- Crate `news` kiểm thử được bằng `PageSource`/`Llm` giả, RSS từ server cục bộ và SQLite tạm.
