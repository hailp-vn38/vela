# 08: `list_items` của admin lấy path từ index

Status: resolved
Blocked by: 03
Spec: ../spec.md (user story 7)
Thiết kế: .scratch/wiki-scale-optimization/design.md#giai-đoạn-3-đọc-và-hiển-thị-chỉ-admin

## Mục tiêu

`list_items` ([pages.rs](../../../crates/vela-server/src/app/admin/knowledge/pages.rs)) không duyệt `tree()` toàn vault và sắp xếp mọi path chỉ để lấy `limit` trang đầu. (Việc đọc file vốn đã lười: chỉ đọc `limit` file.)

## Phạm vi

- Thêm vào crate `wiki` một hàm công khai, gọn, trả `limit` path đầu theo thứ tự `rel_path` của một scope, đọc từ bảng `documents` (có chạy `sync()` trước). Không thêm tuỳ chọn lọc nào ngoài scope.
- `list_items` dùng hàm này rồi đọc nội dung `limit` file như hiện nay.
- Thứ tự và nội dung kết quả giữ nguyên, kể cả việc có hay không có `index.md`/`log.md`: so với hành vi hiện tại và giữ đúng như vậy.
- Một khác biệt có chủ ý: `collect_markdown` hiện nhận đuôi `.md` không phân biệt hoa thường, còn index (và `Corpus`, graph) chỉ nhận `.md` chữ thường. Sau ticket này, file `.MD`/`.Md` không còn trong danh sách, giống graph và tìm kiếm. File không UTF-8 vốn đã bị bỏ qua ở cả hai bên. Khác biệt này đã ghi trong tài liệu thiết kế.
- Graph chế độ `query`: không đổi trong ticket này. Ghi số đo sau ticket 04 vào tài liệu; nếu vẫn chậm rõ thì mở ticket mới.

## Tiêu chí xong

- [x] Test của `vela-server` cho endpoint danh sách Knowledge PASS, không sửa assertion.
- [x] Test trong `wiki` cho hàm mới: đúng scope, đúng thứ tự, đúng `limit`, có `index.md` theo đúng hành vi hiện tại.
- [x] `scripts/agent-test.sh` cho toàn package `vela-server` PASS.

## Comments

- Đo endpoint Admin `scope=query` trực tiếp bằng fixture 5.000 trang wiki sau ticket 07: request đầu (cold) 3.347s, request tiếp theo 0.054s. Cold route vẫn chậm rõ; mở ticket 12 để triage riêng đường cold, không đổi query graph trong ticket này.
- `package wiki` PASS (13 tests) ở nhánh tích hợp trước commit git-sync song song. Full `package vela-server` còn pending: lib 1451/1465 passed (14 ignored), các nhóm khác chạy trước `config_audio` đều passed; dừng khi `application_rejects_missing_local_model_artifacts_before_binding` tải model TTS thật qua HTTPS. Không xem đây là package PASS.

- 2026-12-16: `scripts/agent-test.sh run -- cargo test --quiet -p vela-server -- --skip application_rejects_missing_local_model_artifacts_before_binding` PASS (exit 0, 618 s), trên nhánh có thêm ticket 12 và ghi index theo lô. Test bị bỏ tải model TTS thật qua HTTPS, là gate opt-in theo `docs/testing/00-test-strategy.md`. Đóng ticket.
