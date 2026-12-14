# 10: `knowledge-ui`: cập nhật cây theo path và virtual scrolling

Status: ready-for-agent
Blocked by: 09
Spec: ../spec.md (user story 7)
Thiết kế: docs/knowledge/wiki-scale-optimization.md#giai-đoạn-3-đọc-và-hiển-thị-chỉ-admin

## Mục tiêu

Cây thư mục trong `packages/knowledge-ui` (`KnowledgePage.vue`, `refreshTree()`) không nạp lại toàn bộ sau mỗi thao tác hay mỗi event, và cuộn mượt với hàng nghìn node.

## Phạm vi

- Khi nhận event có danh sách path (không `truncated`): thêm, xoá hoặc cập nhật đúng các node đó trong cây đang giữ. Thao tác của chính người dùng (tạo, đổi tên, xoá) cũng cập nhật cục bộ như vậy.
- Chỉ gọi `refreshTree()` toàn bộ khi event có `truncated: true` hoặc khi kết nối lại.
- Virtual scrolling cho danh sách node đang hiện (cây đã làm phẳng theo trạng thái mở/đóng). Dùng thư viện đã có trong `package.json` nếu có; nếu không, tự viết phiên bản tối thiểu với chiều cao hàng cố định.
- Giữ nguyên hành vi chọn, mở rộng và kéo thả hiện có.

## Tiêu chí xong

- [ ] Test đơn vị cho hàm áp dụng danh sách path vào cây: thêm file vào thư mục chưa có, xoá file cuối cùng của thư mục, đổi tên.
- [ ] Kiểm tra trên trình duyệt với vault mẫu khoảng 5.000 file: sửa một trang không làm cây nạp lại, cuộn mượt, trạng thái mở/đóng được giữ.
- [ ] Lint và test của `knowledge-ui` PASS.
