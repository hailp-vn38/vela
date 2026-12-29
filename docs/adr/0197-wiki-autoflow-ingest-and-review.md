# ADR 0197 — Wiki Auto-Flow: ingest, tự review và tổng hợp

Status: Chấp nhận, đang áp dụng. Bước review chưa chạy với model thật.
Gom từ: 0123, 0125, 0136, 0167, 0178.

## Bối cảnh

Nguồn được thêm liên tục vào `sources/`. Việc đưa vào wiki phải tự chạy, không trùng, và một nguồn hỏng không được chặn các nguồn khác.

## Quyết định

### Ingest

1. Mỗi nguồn là một Task, khóa `ingest:<đường dẫn>`, chạy thẳng `wiki_ingestor`. Tạo lại cùng khóa trả về Task đang chạy, nên restart không tạo trùng.
2. Chạy tuần tự, mỗi lúc một Task Auto-Flow, vì nhiều nguồn thường sửa cùng trang. Có Task wiki chạy tay thì chờ nó xong.
3. Đợi `sources/` yên 30 giây rồi mới bắt đầu, để không đọc file đang chép dở. Nguồn do tool ghi được báo thẳng.
4. Có trang tóm tắt chưa phải là xong. Nguồn còn dở khi trang nhắc tới mục chưa tồn tại, hoặc nguồn mới hơn trang.
5. Hỏng 3 lần thì nguồn bị cách ly. Số lần đếm từ Task; lỗi provider không tính, và cả vòng chờ 30 phút. Nguồn ra khỏi cách ly khi đủ trang, khi file được sửa, hoặc khi Admin giải phóng.

### Thu thập

6. Danh tính của nguồn nằm ở nội dung: `video_id` hoặc hash. Thêm lại là no-op, trừ khi ép buộc.
7. `sources/` chỉ chứa nội dung gốc. Tiến độ thu thập nằm trong `collection_items` của database server, không dựa vào trí nhớ của LLM.

### Review

8. Hết hàng đợi ingest, `wiki_reviewer` (chỉ đọc) so trang với nguồn. Kết quả nộp qua `wiki_review_submit`; server từ chối cả lượt nộp nếu có trích dẫn không nằm trong file.
9. Có lỗi thì `wiki_ingestor` sửa một lần rồi review lại. Vẫn lỗi thì ghi `unresolved` và đi tiếp.
10. Trạng thái theo hash của nguồn, ở bảng `wiki_reviews`. Tắt agent `wiki_reviewer` là tắt cả bước.
11. Không có bước người duyệt.

### Tổng hợp

12. `wiki_curator` chỉ chạy khi hàng đợi trống và vault đã đổi từ lần trước.

## Lựa chọn đã loại

- Một Task cho cả lô nguồn: một nguồn hỏng kéo cả lô, và context phình to.
- Duyệt tay trước khi xuất bản: hàng đợi duyệt không có ai xử lý.

## Hệ quả

- Nguồn đạt ngay tốn thêm một Task, nguồn phải sửa tốn thêm ba.
- Nên chọn model cho `wiki_reviewer` khác `wiki_ingestor`.
- Tổng hợp có thể chạy nhiều lần khi nguồn tới chậm.
