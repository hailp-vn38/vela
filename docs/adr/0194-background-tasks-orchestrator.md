# ADR 0194 — Task nền chạy trên orchestrator

Status: Chấp nhận, đang áp dụng.
Gom từ: 0092, 0093, 0094, 0095, 0097, 0098, 0099-rust-executable-plugin-runtime, 0101, 0102-job-llm-activity-database-sql, 0102-shared-plugin-runtime, 0103-hierarchical-agent-job-v2, 0103-unified-job-detail-read-only-timeline, 0113, 0114-core-operations-in-process, 0114-opencode-agent-session-tool-delegation, 0115-core-plugin-activation-policy, 0115-job-owned-local-artifacts-v3, 0116, 0117-core-tts-provider-pinning, 0126-core-document-anydoc-and-large-tool-results, 0126-yt-dlp-cli-provisioned-core-runtime, 0127, 0133, 0134, 0140.

## Bối cảnh

Việc dài (nghiên cứu, thu thập, làm video, ingest wiki) không được phụ thuộc vào kết nối thoại hay tab trình duyệt, và phải chạy tiếp sau restart.

## Quyết định

### Sở hữu

1. Task thuộc crate `orchestrator` và nằm trong `orchestrator.db`: session, run, Task, followup, schedule, tool operation, artifact. Tạo Task và gửi lượt đầu nằm trong một transaction.
2. Server ghép runtime qua ba port: `ModelGateway` gọi LLM, `HostTool` chạy tool, `Clock`. Tool media, web, YouTube, PDF và báo cáo thuộc server.
3. `features.orchestrator` là công tắc duy nhất. Tính năng tắt hoặc hỏng thì Voice vẫn chạy.
4. Voice dùng tool `task_*` trong phạm vi `device:<id>`. `task_delete` chỉ dành cho Admin. API vẫn dùng đường dẫn `/api/admin/jobs*`.
5. Agent nền không dùng tài nguyên dành cho Voice ([ADR 0182](0182-workers-capacity-and-admission.md)).

### Chạy

6. Root giao việc cho Sub-Agent. Sub-Agent là session riêng, không giao việc tiếp, và chỉ trả kết quả có giới hạn cho Root.
7. LLM lỗi tạm thời thì thử lại nhanh có giới hạn trong bước, rồi chuyển sang `waiting_retry` có mốc thời gian và nhả worker. Lỗi cần người xử lý thì `waiting_user`.
8. Mỗi lượt có ngân sách. Từ 80% model được nhắc gói gọn; ở 100% thì dừng, giữ kết quả từng phần với mã `BUDGET_EXHAUSTED`. Chạm giới hạn số bước là `STEP_LIMIT_REACHED`. Cả hai là `stopped`, không phải hoàn thành.
9. Tool ghi không rõ kết quả thì không tự chạy lại. Admin ghi kết luận đã kiểm tra. Tool dài lưu tiến trình trong `tool_operations` và nối lại bằng cùng `invocation_id`.
10. Artifact thuộc Task, bất biến, và tên file hiển thị không bao giờ là khóa lưu trữ.
11. Trang chi tiết Task là phép chiếu chỉ đọc từ dữ liệu bền, không có nhật ký thứ hai.

### Recipe

12. Quy trình đã biết trước các bước là Task Recipe viết bằng Rust. Recipe là hàm thuần của tham số và transcript, chạy như một Root agent mà "model" là code. Bước cần phán đoán thì giao Sub-Agent.
13. Recipe ghim phiên bản trong Task. Binary không còn phiên bản đó thì báo `RECIPE_VERSION_UNAVAILABLE`, không chạy bản khác.

## Đã bỏ

Job engine cũ với DAG, plugin Python/Rust, container runner và Core Plugin đã bị xóa khỏi code; migration `0005_drop_legacy_job_tables.sql` xóa các bảng của nó. Hai lý do chính: vận hành nặng so với một server cá nhân, và plugin do bên thứ ba viết chưa từng là nhu cầu thật. Ba nguyên tắc của nó còn hiệu lực là 9, 10 và 11 ở trên.

## Lựa chọn đã loại

- Để LLM tự quyết từng bước của quy trình lặp lại: mỗi lần chạy một khác và tốn token.
- Tự chạy lại tool ghi sau restart: có thể tạo trùng.

## Hệ quả

- Thêm tool nền nghĩa là thêm code vào server và build lại.
- Đổi LLM giữa chừng làm lượt bị gián đoạn không tự chạy tiếp.
