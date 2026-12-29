# ADR 0179 — Một tiến trình, một chuỗi khởi động, ranh giới crate

Status: Chấp nhận, đang áp dụng.
Gom từ: 0001, 0012-v1-release-gates, 0028, 0066, 0067, 0075, 0158, 0166.

## Bối cảnh

Server chạy trên máy cá nhân hoặc homelab, một người vận hành. Không cần scale độc lập từng phần, nên ưu tiên ít thành phần và ít kiểu hỏng.

## Quyết định

1. **Một binary Rust.** HTTP, OTA, WebSocket thoại, Admin API và agent nền chạy trong một process Tokio/Axum. Không có Redis, broker bắt buộc hay microservice.
2. **Một process sở hữu mỗi database SQLite.** Không NFS/SMB, không nhiều process cùng ghi. `orchestrator.db` có `owner.lock` riêng.
3. **`app::Startup` là interface khởi động duy nhất.** Thứ tự cố định: validate config → mở database và migrate → khôi phục hội thoại wiki đang dở → provider → services → background → router. Lỗi nêu đúng bước hỏng và không mang text của provider, vì text đó có thể chứa credential.
4. **Dựng router không khởi chạy task.** Task chạy lâu nằm trong `start_background`, hàm này idempotent. Test cần scheduler thì tự gọi.
5. **Shutdown có hạn.** SIGINT/SIGTERM dừng nhận việc mới, drain session trong `shutdown.grace_ms` (mặc định 15.000, từ 1.000 đến 60.000), gửi `tts:stop` nếu cần, đóng WebSocket 1001 rồi buộc dừng phần còn lại. History và usage chỉ flush best-effort trong cùng hạn. Restart từ Admin web đi qua đúng trình tự này rồi `exec` lại ([ADR 0193](0193-admin-api-auth-and-system-settings.md)).
6. **`/health` là liveness, `/ready` là readiness.** `/ready` chỉ chứng minh phần server sở hữu đủ để nhận kết nối mới, gồm một truy vấn database. Nó không thử External MCP và không nạp lại model.
7. **Handshake cho qualification.** `VELA_BOUND_ADDRESS_FILE` và `VELA_STARTUP_NONCE` đi theo cặp. Khi bật, server bind `127.0.0.1:0` rồi ghi nguyên tử một file gồm nonce, PID và địa chỉ. File này chỉ để tìm địa chỉ, không chứng minh Ready.
8. **Crate trong workspace là logic thuần, nói chuyện với bên ngoài qua port.** Crate không đọc file config của server, không chứa prompt sản phẩm và không phụ thuộc `vela-server`:

   | Crate | Phần sở hữu |
   | --- | --- |
   | `orchestrator` | Agent, session, Task, schedule, `orchestrator.db` |
   | `wiki` | Vault, index, graph, sync, tool wiki |
   | `news` | Thu thập RSS, chi tiết bài, `news.sqlite` |
   | `web-crawl` | Frontier, scope, trích liên kết |
   | `browser` | Điều khiển trình duyệt qua CDP |
   | `llm-gateway`, `llm-types` | Tài khoản, lease, wire HTTP; kiểu dữ liệu LLM dùng chung |
   | `secrets` | Mã hóa credential |
   | `recurrence` | Lần chạy kế tiếp của biểu thức cron theo múi giờ |
   | `music` | Danh mục và trình phát nhạc, chạy trên panel |

   `orchestrator` và `wiki` không phụ thuộc nhau; server ghép chúng.
9. **Port chỉ có khi có ít nhất hai adapter**, thường là server và test.
10. **Hoàn thành một bản phát hành cần ba cổng độc lập phần cứng:** đúng giao thức, client độc lập kết nối được, và pipeline thoại thật. Thử trên phần cứng là kiểm tra bổ sung.

## Lựa chọn đã loại

- Library riêng repo cho orchestrator và wiki: mỗi thay đổi runtime phải phát hành thư viện rồi mới sửa server.
- Đọc log để biết server đã sẵn sàng: dễ lệch và có race khi giữ chỗ port.

## Hệ quả

- Triển khai và backup đơn giản, nhưng không chạy active-active được.
- Đổi schema giữa hai phiên bản phải theo [ADR 0192](0192-database-secrets-privacy-and-backup.md).
