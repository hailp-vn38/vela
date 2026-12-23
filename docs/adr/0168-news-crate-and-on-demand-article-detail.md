# ADR 0168 — Crate `news` thuần, chi tiết bài lấy khi xem qua Lightpanda

Status: Accepted, 2026-12-08.
Amended by: [ADR 0175](0175-news-content-fetched-ahead.md), thay Decision 3.
Keeps: [ADR 0158](0158-single-startup-sequence-and-side-effect-free-router.md) cho thứ tự khởi động và quyền sở hữu background task.

## Context

Cần một page tổng hợp tin tức từ nhiều nguồn RSS trong admin web, tiêu đề tự dịch, xem chi tiết bài dạng Markdown. Dịch toàn văn mọi bài theo lịch tốn LLM cho những bài không ai đọc, và lưu toàn văn lâu dài vượt quyền sử dụng của nguồn tin.

## Decision

1. Đặt thu thập RSS, lưu trữ, lượt thu thập, vòng lịch, dịch và cache chi tiết trong crate thuần `crates/news`, theo mẫu `wiki`. Crate có database SQLite riêng (`news.sqlite`, rusqlite), không nằm trong database của vela. Crate khai báo hai port `PageSource` và `Llm`; `vela-server` cài đặt chúng, tạo task chạy vòng lịch của crate (`run_schedule`) và cung cấp REST. Chạy trong process vela, chưa có binary MCP.
2. Lượt thu thập chạy lần lượt từng nguồn theo giờ cấu hình (mặc định hai lần mỗi ngày) và khi bấm làm mới; chỉ dịch **tiêu đề**, theo lô.
3. Nội dung chi tiết chỉ lấy khi người dùng mở bài: Lightpanda qua `crate::browser` role `News` xuất Markdown, LLM dịch nếu cần, cache 7 ngày.
4. Không có LLM thì hiển thị bản gốc. Không dùng crate `web-crawl`.
5. Vòng lịch nằm trong crate, khác [ADR 0162](0162-web-crawl-engine-boundary.md) (lịch crawl thuộc server). Lý do: lịch của News chỉ phụ thuộc settings trong `news.sqlite` của chính crate, không cần bí mật hay storage của server, nên để trong crate thì test được bằng `Clock` giả mà không cần vela. Server vẫn sở hữu task chạy vòng lịch theo ADR 0158.
6. URL nguồn và link bài là dữ liệu không tin cậy: crate từ chối địa chỉ nội bộ trước khi tải RSS hay mở trang; trang trả status khác 2xx hoặc chặn bot không được cache.
7. CRUD nguồn, chủ đề và settings trong REST News là ngoại lệ với quy ước revision/`If-Match` và central `admin_audit_events` của ADR 0054/0058. Chúng ghi trong `news.sqlite` độc lập nên không thể commit audit vào control-plane DB trong cùng transaction; News không lưu credential hoặc policy truy cập, và dữ liệu auxiliary này vốn không thuộc backup control plane. Các cập nhật đồng thời dùng lần ghi sau cùng. Nếu phạm vi này chuyển sang dữ liệu bảo mật hoặc cần khôi phục/audit tập trung, phải chuyển mutation vào transaction có revision và audit tương ứng.

Chi tiết nằm trong [thiết kế News](../news-design.md).

## Consequences

- Chi phí LLM theo lịch chỉ là dịch tiêu đề; dịch toàn văn chỉ xảy ra cho bài được đọc.
- Lần mở bài đầu tiên chậm vài giây, tới khoảng 90 giây khi dịch bài dài; page phải có trạng thái đang tải. Bài trên 40 000 ký tự không được dịch.
- Tiêu đề và summary giữ 90 ngày (Settings chọn được 1–7 ngày), toàn văn 7 ngày.
- Thêm một role vào `crate::browser`; Lightpanda là endpoint CDP ngoài, cấu hình trong `config.toml`.
- Vòng lịch là nơi duy nhất chạy một lượt thu thập; bấm làm mới khi đang có lượt chạy thì gộp vào lượt đó, nên không có hai lượt song song.
- Backup/import theo [ADR 0131](0131-database-backup-export-and-transactional-import.md) không bao gồm tin tức. Bài viết thu thập lại được; nguồn và settings mất khi mất file `news.sqlite`.
- Crate `news` kiểm thử được bằng `PageSource`/`Llm` giả, RSS từ server cục bộ và SQLite tạm.
