# ADR 0178 — Review trang Wiki với nguồn sau khi ingest, tự sửa một lần

Status: Chấp nhận, 2026-12-28. Đã triển khai, chưa chạy với model thật.

## Context

`wiki_lint` chỉ kiểm tra cấu trúc. Phần đối chiếu nội dung nằm trong skill của `wiki_curator`, nhưng curator chỉ chạy khi có việc tổng hợp hoặc lỗi cấu trúc, và kết quả chỉ nằm trong câu trả lời.

## Decision

1. Sau khi hết nguồn cần ingest, Auto-Flow chạy `wiki_reviewer` cho từng nguồn vừa ingest, trước bước tổng hợp để trang tổng hợp không dựa trên nội dung sai. Agent này chỉ đọc.
2. Kết quả nộp qua tool `wiki_review_submit`. Server tự kết luận đạt khi không còn lỗi, và từ chối cả lượt nộp nếu có trích dẫn không nằm trong file được nêu.
3. Có lỗi thì `wiki_ingestor` sửa đúng các lỗi đó một lần, rồi review lại. Vẫn lỗi, hoặc hai lượt review không nộp được kết quả, thì ghi trạng thái `unresolved` và một dòng cảnh báo trong log rồi đi tiếp. Bước tổng hợp không bị chặn.
4. Trạng thái nằm ở bảng `wiki_reviews`, theo hash của **nguồn**. Curator sửa trang không làm review chạy lại. Ingest lại nội dung không đổi thì không được thêm lượt sửa.
5. Nguồn ingest trước khi có tính năng này không được review. Tắt agent `wiki_reviewer` là tắt cả bước.
6. Lỗi provider không tính vào lượt review hay lượt sửa.

## Consequences

- Nguồn đạt ngay tốn thêm một Task, nguồn phải sửa tốn thêm ba.
- Review bằng model vẫn có thể sai. Nên chọn cho `wiki_reviewer` model khác với `wiki_ingestor`.
- Không có bước người duyệt: các route `/knowledge/reviews*`, bảng duyệt trên Admin web và thông báo riêng của review đã bị gỡ. Nguồn `unresolved` chỉ được review lại khi được ingest lại; nội dung đổi hoặc người vận hành chạy phân tích lại thì có thêm lượt sửa.
