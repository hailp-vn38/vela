# 10: `knowledge-ui`: cập nhật cây theo path và virtual scrolling

Status: ready-for-agent
Spec: ../spec.md (user story 7)
Thiết kế: docs/knowledge/wiki-scale-optimization.md#giai-đoạn-3-đọc-và-hiển-thị-chỉ-admin

Không phụ thuộc ticket 09: event `knowledge_changed` hiện đã có `paths` và `truncated`.

## Mục tiêu

Trang Knowledge (`packages/knowledge-ui/src/KnowledgePage.vue`) không nạp lại toàn bộ cây và các phần khác sau mỗi thao tác hay mỗi event, và cây cuộn mượt với hàng nghìn node.

## Phạm vi

- Một hàm thuần (file riêng, không đặt trong `KnowledgePage.vue`) áp dụng danh sách path vào cây đang giữ: thêm, xoá hoặc cập nhật đúng các node đó, kể cả thư mục cha được tạo hoặc trở nên rỗng. Metadata của node mới hoặc vừa sửa lấy cho đúng các path đó, không gọi `treeMetadata` cho cả space.
- Handler `knowledgeBackend.onChange` (trong `onMounted`) hiện gọi `refreshTree`, `refreshHealth`, `refreshGraph` và mở lại trang đang chọn cho mọi event. Đổi thành:
  - `changed`/`external` có `paths`: áp dụng path vào cây; chỉ mở lại trang đang chọn nếu path của nó có trong danh sách; graph và health nạp lại một lần, gộp (debounce) nhiều event liên tiếp;
  - event có `truncated: true`, event `reindexed`, hoặc kết nối lại: `refreshTree()` toàn bộ như hiện nay.
- Thao tác của chính người dùng (tạo, đổi tên, xoá, upload) đã phát event `changed` kèm `paths` ngay lập tức (`knowledgeBackend.ts`, các lời gọi `publish`). Bỏ lời gọi `refreshTree()` ngay sau các thao tác đó và dựa vào event này, thay vì viết cập nhật cục bộ riêng cho từng chỗ. Giữ `refreshTree()` ở chỗ đổi space và lần nạp đầu.
- Virtual scrolling cho danh sách node đang hiện (cây đã làm phẳng theo trạng thái mở/đóng). `package.json` chưa có thư viện nào cho việc này: tự viết phiên bản tối thiểu với chiều cao hàng cố định, trong một component hoặc composable riêng.
- Giữ nguyên hành vi chọn, mở rộng, kéo file và thả vào thư mục hiện có (`startDraggingVaultFile`, `onFolderDragOver`).

## Tiêu chí xong

- [ ] Test đơn vị cho hàm áp dụng danh sách path vào cây: thêm file vào thư mục chưa có, xoá file cuối cùng của thư mục, đổi tên (hai path from/to).
- [ ] Kiểm tra trên trình duyệt với vault mẫu khoảng 5.000 file: sửa một trang không gọi lại endpoint cây, cuộn mượt, trạng thái mở/đóng được giữ.
- [ ] `scripts/agent-test.sh web test` và `scripts/agent-test.sh web typecheck` PASS.
