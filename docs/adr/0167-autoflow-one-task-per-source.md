# ADR 0167 — Wiki Auto-Flow: mỗi nguồn một Task, chạy thẳng `wiki_ingestor`

Status: Đề xuất, 2026-12-06.
Supersedes (khi chấp nhận): các điều khoản về chặng 10 nguồn, cách ly theo chặng và vị trí Collection Ledger của [ADR 0136](0136-collection-ledger-and-bounded-autoflow-batches.md). Các điều khoản khác của 0136 giữ nguyên.
Depends on: [ADR 0166](0166-orchestrator-wiki-workspace-crates.md).

## Context

ADR 0136 cho Auto-Flow nhận tối đa 10 nguồn mỗi chặng: một Task `wiki_root`, root gọi `wiki_ingestor` cho từng nguồn, tuần tự, mỗi lần một session con mới, rồi truyền danh sách nguồn vừa xong để dùng lại slug. Số lần thử của từng nguồn nằm trong bảng `source_ingest_attempts` của `tasks.db`.

Như vậy chất lượng ingest đã được quyết định ở mức từng nguồn; chặng chỉ gom các lần gọi dưới một session điều phối. Cách gom này có giá:

- Task chặng thất bại thì chỉ nguồn đầu tiên còn dở bị tính lỗi; các nguồn sau không biết đã được thử hay chưa.
- Trạng thái "đã thử N lần" nằm ở ledger riêng, tách khỏi Task, nên phải đối chiếu hai nơi.
- Session `wiki_root` dồn kết quả của nhiều lần ingest và có thể phải nén giữa chặng.

ADR 0166 chuyển auto-flow về server và cho Task một `dedupe_key` duy nhất trên Task chưa kết thúc.

## Decision

1. **Mỗi nguồn pending là một Task** với `dedupe_key = "ingest:<đường dẫn nguồn>"` và nguồn `Autoflow`. Tạo lại với cùng key khi Task đang chạy trả về Task đó, nên restart giữa chừng không tạo trùng và không cần đối chiếu.
2. **Task chạy thẳng agent làm việc.** Task ingest có agent gốc `wiki_ingestor`; Task tổng hợp/lint có agent gốc `wiki_curator`. `wiki_root` không tham gia auto-flow; nó vẫn dùng cho Task tay, phân tích nguồn và Custom Sub-Agent của Flow `wiki`.
3. **Tuần tự.** Chỉ một Task auto-flow chạy tại một thời điểm, nguồn xếp theo đường dẫn. Nhiều nguồn thường sửa cùng trang entity/concept; chạy song song sẽ ghi đè nhau và tạo slug trùng.
4. **Server giữ ngữ cảnh giữa các nguồn.** Prompt của Task ingest gồm đường dẫn nguồn, ghi chú ingest dở nếu có, và các nguồn cùng topic vừa ingest xong (thay danh sách `wiki_root` từng truyền).
5. **Chỉ bắt đầu khi việc ghi nguồn đã xong.** Giữ quy tắc của ADR 0136: còn Task không phải Voice đang chạy thì chờ, tối đa 2 giờ mỗi chu kỳ. Thêm: danh sách file trong `sources/` phải không đổi qua một chu kỳ quét, để file chép tay theo lô không bị ingest khi đang chép dở. Nguồn do tool ghi được báo thẳng, không phải chờ chu kỳ quét.
6. **Số lần thử đếm từ Task, không có ledger.** Một lần thử là một Task cùng key kết thúc sau lần sửa file cuối (và sau lần người vận hành giải phóng, nếu có), thuộc một trong hai loại: thất bại không do provider, hoặc hoàn tất nhưng lint vẫn báo nguồn còn dở. Lỗi provider không tính. Đủ 3 lần thì nguồn bị cách ly; nguồn tự ra khỏi cách ly khi đã đủ trang hoặc khi file được sửa. Người vận hành giải phóng qua Admin; việc này chỉ ghi thời điểm giải phóng, không xóa Task.
7. **Tổng hợp chỉ khi hàng đợi trống**, và chỉ khi trạng thái vault khác lần tổng hợp trước.
8. **Collection Ledger và lựa chọn deferred nằm trong `voice-agent.db`** của server. Ledger không lưu `task_id`.

## Considered Options

- **Giữ chặng 10 nguồn, chuyển `source_ingest_attempts` về `voice-agent.db`:** ít Task hơn trên Admin, nhưng trạng thái ingest nằm ở hai nơi và lỗi chặng vẫn không quy được cho đúng nguồn.
- **Mỗi nguồn một Task nhưng vẫn qua `wiki_root`:** root chỉ còn chuyển tiếp một lời gọi, tốn thêm một lượt model mỗi nguồn mà không thêm phán đoán nào.
- **Ingest song song nhiều nguồn:** nhanh hơn với lô lớn, nhưng các nguồn tranh nhau sửa cùng trang và mất tính dùng lại slug mà ingest tuần tự đang bảo đảm.
- **Chỉ chờ `sources/` ổn định, bỏ quy tắc chờ Task 2 giờ:** collector chậm có thể ngừng ghi lâu hơn một chu kỳ quét giữa hai video, nên auto-flow sẽ bắt đầu khi playlist mới thu được một phần.

## Consequences

- Admin thấy một Task cho mỗi nguồn; danh sách lọc theo nguồn `Autoflow`.
- Chi phí token gần như không đổi so với chặng (mỗi nguồn vẫn một session ingestor), bớt một lượt `wiki_root` mỗi nguồn.
- `wiki_ingestor` và `wiki_curator` phải làm được agent gốc của Task (mode `All`), và vẫn nhận Required Job Skill như ADR 0143.
- Custom Sub-Agent của Flow `wiki` (ADR 0129) không tham gia auto-flow, vì `wiki_root` không còn điều phối nó. Chúng vẫn dùng được trong Task tay.
- Kiểm tra "Task wiki đang chạy" (Git sync, thông báo) dựa vào nguồn `Autoflow` thay cho agent `wiki_root`.
