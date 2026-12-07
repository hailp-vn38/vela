# ADR 0167 — Wiki Auto-Flow: mỗi nguồn một Task, chạy thẳng `wiki_ingestor`

Status: Chấp nhận, 2026-12-06.
Supersedes (khi chấp nhận): các điều khoản về chặng 10 nguồn, cách ly theo chặng, chờ Task thu thập tối đa 2 giờ và vị trí Collection Ledger của [ADR 0136](0136-collection-ledger-and-bounded-autoflow-batches.md). Các điều khoản khác của 0136 giữ nguyên.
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
2. **Task chạy thẳng agent làm việc.** Task ingest có agent gốc `wiki_ingestor`; Task tổng hợp/lint có agent gốc `wiki_curator`. `wiki_root` không tham gia auto-flow; nó vẫn dùng cho Task tay, phân tích nguồn và Custom Sub-Agent của Flow `wiki`. Hai agent làm việc làm agent gốc được nhưng không hiện trong danh sách agent cho người dùng chọn; danh sách đó chỉ gồm agent gốc chính.
3. **Tuần tự.** Chỉ một Task auto-flow chạy tại một thời điểm, nguồn xếp theo đường dẫn. Nhiều nguồn thường sửa cùng trang entity/concept; chạy song song sẽ ghi đè nhau và tạo slug trùng.
4. **Server giữ ngữ cảnh giữa các nguồn.** Prompt của Task ingest gồm đường dẫn nguồn, ghi chú ingest dở nếu có, và các nguồn cùng topic vừa ingest xong (thay danh sách `wiki_root` từng truyền).
5. **Không chạy cùng Task wiki khác.** Còn Task tay có agent gốc là agent wiki (`wiki_root`, `wiki_ingestor`, `wiki_curator`) đang chạy thì auto-flow chờ nó xong, không giới hạn thời gian, như trước đây với Task `wiki_root`. Git sync và thông báo coi Task wiki là Task auto-flow hoặc Task có agent gốc là agent wiki.
6. **Không chờ Task thu thập.** Bỏ quy tắc của ADR 0136 "còn Task không phải Voice đang chạy thì chờ, tối đa 2 giờ". Auto-flow chỉ đợi danh sách file trong `sources/` không đổi qua một chu kỳ quét, để file chép tay theo lô không bị ingest khi đang chép dở. Nguồn do tool ghi được báo thẳng, không phải chờ chu kỳ quét. Mỗi nguồn là một Task độc lập, nên ingest nguồn đầu tiên của một playlist trong khi collector còn tải các video sau không làm hỏng gì.
7. **Số lần thử đếm từ Task, không có ledger.** Một lần thử là một Task cùng key kết thúc sau lần sửa file cuối (và sau lần người vận hành giải phóng, nếu có), thuộc một trong hai loại: kết thúc không thành công (lỗi, bị hủy, gián đoạn) mà không do provider, hoặc hoàn tất nhưng lint vẫn báo nguồn còn dở. Lỗi provider không tính; sau lỗi provider cả vòng chờ rồi mới thử lại. Đủ 3 lần thì nguồn bị cách ly; nguồn tự ra khỏi cách ly khi đã đủ trang hoặc khi file được sửa. Người vận hành giải phóng qua Admin; việc này chỉ ghi thời điểm giải phóng, không xóa Task.
8. **Tổng hợp chỉ khi hàng đợi trống**, và chỉ khi trạng thái vault khác lần tổng hợp trước. Tổng hợp lỗi không do provider thì chờ vault đổi mới thử lại; lỗi provider thì thử lại sau một khoảng chờ.
9. **Collection Ledger và lựa chọn deferred nằm trong `voice-agent.db`** của server. Ledger không lưu `task_id`.

## Considered Options

- **Giữ chặng 10 nguồn, chuyển `source_ingest_attempts` về `voice-agent.db`:** ít Task hơn trên Admin, nhưng trạng thái ingest nằm ở hai nơi và lỗi chặng vẫn không quy được cho đúng nguồn.
- **Mỗi nguồn một Task nhưng vẫn qua `wiki_root`:** root chỉ còn chuyển tiếp một lời gọi, tốn thêm một lượt model mỗi nguồn mà không thêm phán đoán nào.
- **Ingest song song nhiều nguồn:** nhanh hơn với lô lớn, nhưng các nguồn tranh nhau sửa cùng trang và mất tính dùng lại slug mà ingest tuần tự đang bảo đảm.
- **Giữ quy tắc chờ Task thu thập tối đa 2 giờ của ADR 0136:** quy tắc này có lý khi một chặng gom nhiều nguồn và tổng hợp ngay sau đó. Với mỗi nguồn một Task, chờ không còn bảo vệ gì, mà mọi Task không phải Voice (kể cả Task không thu thập) đều làm wiki trễ tới 2 giờ.

## Consequences

- Admin thấy một Task cho mỗi nguồn; danh sách lọc theo nguồn `Autoflow`.
- Wiki được ingest ngay khi nguồn đầu tiên của một lần thu thập được ghi. Task tổng hợp có thể chạy giữa hai video của một collector chậm; khi nguồn mới tới, chữ ký vault đổi và tổng hợp chạy lại sau khi hàng đợi trống. Chấp nhận thêm vài lượt tổng hợp đổi lấy việc không chặn wiki.
- Chi phí token gần như không đổi so với chặng (mỗi nguồn vẫn một session ingestor), bớt một lượt `wiki_root` mỗi nguồn.
- `wiki_ingestor` và `wiki_curator` phải làm được agent gốc của Task (mode `All`), và vẫn nhận Required Job Skill như ADR 0143.
- Custom Sub-Agent của Flow `wiki` (ADR 0129) không tham gia auto-flow, vì `wiki_root` không còn điều phối nó. Chúng vẫn dùng được trong Task tay.
- Kiểm tra "Task wiki đang chạy" (Git sync, thông báo) dựa vào nguồn `Autoflow` hoặc agent gốc là agent wiki, thay cho chỉ agent `wiki_root`.
