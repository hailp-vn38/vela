# 09: `/knowledge/events` dùng một watcher chung

Status: ready-for-agent
Spec: ../spec.md (user story 6)
Thiết kế: docs/knowledge/wiki-scale-optimization.md#giai-đoạn-3-đọc-và-hiển-thị-chỉ-admin

## Mục tiêu

Hiện mỗi kết nối SSE cứ 1 giây lại `stat` toàn bộ `wiki/`, `sources/` và file index ([events.rs](../../../crates/vela-server/src/app/admin/knowledge/events.rs)). Thay bằng một watcher chung cho mọi kết nối.

## Phạm vi

- Một watcher (crate `notify`, thêm dependency cho `vela-server`) theo dõi `wiki/` và `sources/`, khởi tạo một lần trong `AppState` khi có kết nối đầu tiên. Phát sự kiện qua `tokio::sync::broadcast`.
- Giữ nguyên định dạng event và hành vi hiện có: `SETTLE_DELAY` gom các thay đổi, `MAX_PATHS` và `truncated`, keep-alive 15 giây, bỏ qua file ẩn.
- Thay đổi chỉ ở index DB (ví dụ sau `embed_pending`): giữ cách phát hiện hiện tại, nhưng chạy một lần cho mọi kết nối thay vì mỗi kết nối một vòng.
- Kết nối bị tụt lại sau broadcast (`Lagged`): gửi một event `truncated: true` để client nạp lại.

## Tiêu chí xong

- [ ] Test: hai kết nối cùng nhận một event khi một file trong `wiki/` đổi.
- [ ] Test: ghi nhiều file liên tiếp trong khoảng settle → một event chứa đủ path.
- [ ] Test: hơn `MAX_PATHS` path → `truncated: true`.
- [ ] Không còn vòng poll theo từng kết nối.
- [ ] `scripts/agent-test.sh` cho `vela-server` PASS.
