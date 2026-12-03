# 08 — `CrawlService`, ghi wiki, Admin API

Status: resolved
Type: task
Phase: C
Blocked by: 03, 04, 05, 06, 07

## Bối cảnh

Mục 8 và 8.1 của tài liệu thiết kế. Ticket này chỉ hỗ trợ `auth = none` và `header`; `captured_cookies`/`form` trả `needs_login` cho tới ticket 10/12.

## Việc cần làm

1. `services/crawl/mod.rs`: `CrawlService::run(flow_id, trigger) -> CrawlRunSummary` theo các bước 1–8 của mục 8 (bước 2 và 6 rút gọn cho `none`/`header`).
2. `fetchers.rs`: dựng `HttpFetcher` với `HttpAuth { hosts: allowed_hosts, headers }`; với `header`, gửi header `header` với giá trị `<scheme> <secret>`, secret lấy bằng `SecretResolver::resolve` từ `crawl_flows.credential` (seal với scope `crawl_flow:<id>`, mục 6.3).
3. `publish.rs`: chuyển HTML theo `content_selector` (fallback `main` → `article` → `body`) sang Markdown, thêm frontmatter, ghi atomic (file tạm tên bắt đầu bằng `.` trong cùng thư mục + rename) vào `sources/crawl/<flow_id>/<slug>-<hash8>.md`. Vùng HTML chọn ở đây giống vùng engine dùng để tính hash. Cùng URL luôn ra cùng đường dẫn.
4. Chỉ một lần chạy tại một thời điểm trên toàn server (mutex hoặc semaphore 1). Run chờ có `status = queued`; flow đã có run `queued`/`running` thì `POST .../run` trả `409`. Lúc khởi động, run `queued`/`running` còn sót được đánh dấu `interrupted`.
5. Lưu `report.known` vào `crawl_pages` và một dòng `crawl_runs`. `crawl_runs.error` không được chứa giá trị bí mật (S4).
6. Admin API (sau xác thực Admin như các route khác): list flow kèm trạng thái và lần chạy gần nhất; get; tạo/sửa/xoá flow user; bật/tắt; đặt credential (write-only, seal vào `crawl_flows.credential`; đọc chỉ trả metadata đã che như Provider); `POST .../run` chạy ngay (trả `run_id`, chạy nền); list `crawl_runs` của flow.
7. Dọn: shutdown huỷ lần chạy đang dở.

## Acceptance

- [ ] Test end-to-end với HTTP server cục bộ và wiki tạm:
  - chạy flow `none` → file `.md` xuất hiện đúng đường dẫn, frontmatter đúng;
  - chạy lần hai không đổi nội dung → không ghi file nào, `crawl_runs` ghi `changed = 0`;
  - flow `header` → server cục bộ nhận header; redirect sang host khác không nhận (S1);
  - Admin API không bao giờ trả giá trị credential (S4).
- [ ] Hai lần `POST .../run` cho cùng flow: lần hai nhận `409`; hai flow khác nhau không chạy chồng.
- [ ] Test dùng `web-crawl` với feature `test-util` trong `[dev-dependencies]` để gọi server `127.0.0.1`.
- [ ] `targeted <filter> vela-server`, `package vela-server` PASS.

## Comments

**2026-11-26 — implement-spec results.** Commit 8296d4ef. Gates: targeted crawl vela-server 24 tests; package vela-server. Final workspace gate scripts/agent-test.sh full: PASS (688s).
