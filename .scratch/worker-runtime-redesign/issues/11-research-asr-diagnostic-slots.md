# 11 — Nghiên cứu: ASR diagnostic đi vòng qua slot

Status: ready-for-human
Type: research
Phase: E
Blocked by: 05

## Câu hỏi

`AsrWorkerRuntime::diagnostic` dùng `Arc<RetainedPool>` (trước là `Arc<AsrSessionPool>`) làm `AsrProvider` rồi chạy `thread::spawn` riêng trong `workers/asr/diagnostic.rs`. Thread này không đi qua `NativeThreads`, không có slot, không có deadline do supervisor theo dõi và không quarantine được. Ngược lại, VAD diagnostic đi qua slot (`open_diagnostic`, `quarantine_diagnostic`).

1. Khi ASR diagnostic bị hủy giữa chừng (`CancellationToken`), session giữ sẵn có luôn được trả về pool hoặc đánh dấu unhealthy không? Nếu native treo thì sao?
2. `shutdown_acknowledged` có thể trả `true` trong khi một thread ASR diagnostic vẫn giữ session native không? (`active_work()` có tính permit Diagnostic, nhưng thread có thể sống lâu hơn permit.)
3. Chuyển ASR diagnostic sang `open_with(identity, SlotOptions { permit: None, .. })` như VAD có giữ được hành vi mà `ProviderDiagnosticService` mong đợi không?

## Đầu ra

- Câu trả lời dưới `## Answer`, kèm test tái hiện nếu tìm thấy lỗi.
- Đề xuất ticket tiếp theo nếu cần đổi.

## Answer

1. **Hủy diagnostic không đồng nghĩa hủy được lời gọi native đang chạy.** `execute` thoát khi token bị hủy, sau đó service gửi `Cancel` và đợi ACK trong `cleanup_grace` (lời gọi ASR hiện truyền 100 ms); hết thời gian này service chuyển capacity permit vào quarantine. Xem `crates/vela-server/src/workers/asr/diagnostic.rs:53-67`, `crates/vela-server/src/services/provider/diagnostic/execution.rs:43-78` và `crates/vela-server/src/services/provider/diagnostic/runners.rs:201-215`. Worker chỉ kiểm tra lệnh Cancel trước `push_pcm` và sau khi `push_pcm` trả về; nó không thể ngắt lời gọi `push_pcm`/`finish` đang treo. Xem `crates/vela-server/src/workers/asr/diagnostic.rs:112-139`. Nếu Cancel được xử lý, wrapper `AsrSession` trả session về pool sau reset; lỗi thao tác/reset đánh dấu pool unhealthy. ACK chỉ được gửi sau `drop(session)`. Xem `crates/vela-server/src/workers/asr/kind.rs:139-159`, `crates/vela-server/src/workers/retained.rs:117-155` và `crates/vela-server/src/workers/asr/diagnostic.rs:136-138`. Vì vậy session được trả lại hoặc pool bị đánh dấu unhealthy khi luồng kết thúc; khi native call treo, session vẫn nằm trong thread detached và chưa thể được reset/đánh dấu unhealthy.

2. **Qua đường `ProviderDiagnosticService`, `shutdown_acknowledged()` không nên trả `true` khi thread còn giữ session native.** `RuntimeCatalog::admit_diagnostic` lấy permit từ admission của đúng runtime (`crates/vela-server/src/providers/runtime_catalog.rs:160-181`); `active_work()` tính cả counter diagnostic (`crates/vela-server/src/workers/admission/mod.rs:59-68`); và `SlotRuntime::shutdown_acknowledged` yêu cầu `active_work() == 0` (`crates/vela-server/src/workers/slot/mod.rs:580-589`). Service chỉ thả permit sau terminal ACK, hoặc giữ permit trong quarantine khi ACK hết hạn (`crates/vela-server/src/services/provider/diagnostic/execution.rs:43-78`, `crates/vela-server/src/services/provider/diagnostic/mod.rs:46-58,192-209`). ASR gửi ACK sau khi session đã bị drop (`crates/vela-server/src/workers/asr/diagnostic.rs:136-138`), nên một native call còn kẹt sẽ giữ permit trong quarantine và chặn shutdown. Khi thread đã gửi ACK, nó có thể còn thực hiện phần kết thúc rất ngắn, nhưng không còn giữ session native. Điều này dựa trên luồng được admission bởi service; `AsrWorkerRuntime::diagnostic` ghi rõ service sở hữu admission (`crates/vela-server/src/workers/asr/mod.rs:216-228`).

3. **Chuyển sang slot có thể giữ hợp đồng của service nếu bảo toàn ranh giới admission/ACK.** VAD đã minh họa mẫu: service giữ diagnostic permit; worker mở slot với `permit: None`, route event terminal, gửi lệnh close khi hủy, và quarantine slot khi ACK không đến (`crates/vela-server/src/workers/vad/mod.rs:199-212,225-238`, `crates/vela-server/src/workers/vad/diagnostic.rs:68-110,160-189`). ASR có thể dùng `SlotRuntime::open_with` tương tự, nhưng `await_terminal_acknowledgement` chỉ được chấp nhận `Final`/`Failed`/`Cancelled` sau khi session được drop; timeout event không phải native terminal ACK. Khi cleanup hết hạn, cần quarantine slot và để service giữ permit. Service chỉ cần kết quả text hoặc lỗi và không phụ thuộc vào thread API của ASR (`crates/vela-server/src/services/provider/diagnostic/types.rs:153-165`, `crates/vela-server/src/services/provider/diagnostic/runners.rs:201-221`). Hành vi này giữ timeout/quarantine hiện tại và bổ sung accounting trong `NativeThreads` cùng lifecycle của slot.

**Kết luận:** Không thấy phản ví dụ cho việc service-managed ASR diagnostic làm `shutdown_acknowledged()` trả `true` khi native session còn sống; timeout hiện giữ admission permit đến hết process. Khoảng trống còn lại là thread diagnostic không nằm trong `NativeThreads`/slot, nên không được runtime supervisor theo dõi và không có quarantine slot trực tiếp. Không thêm test tái hiện vì các invariants quan sát được đang được bảo đảm bởi service permit/quarantine; nên tạo follow-up code ticket chuyển ASR diagnostic sang slot theo mẫu VAD, đồng thời giữ nguyên thứ tự ACK sau khi drop session và kiểm tra trường hợp native `push_pcm`/`finish` bị kẹt.

## Comments
