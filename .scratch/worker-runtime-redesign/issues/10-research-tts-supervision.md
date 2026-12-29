# 10 — Nghiên cứu: có nên đưa TTS dưới `WorkerSupervisor` không

Status: ready-for-human
Type: research
Phase: E
Blocked by: —

## Câu hỏi

TTS dùng mô hình kéo: `SpeechOutput` (`session/speech_output/pacing.rs`) gọi `TtsWorkerRuntime::poll(lease)`. `TimedOut` và `CleanupTimedOut` chỉ được phát hiện khi có lời gọi `poll`. `cancel_and_detach` sinh một `thread::spawn` mỗi lần hủy để chờ event kết thúc rồi giải phóng hoặc quarantine slot.

1. Có tình huống thực tế nào mà không có ai `poll` một lease TTS còn sống (WS đóng, actor kết thúc, reminder playback) khiến cleanup timeout không bao giờ được phát hiện, ngoài đường `cancel_and_detach`?
2. Số thread do `cancel_and_detach` sinh ra có giới hạn không, khi barge-in hoặc abort xảy ra liên tục?
3. Có thể cho TTS cài `Supervised` chỉ cho phần deadline (cleanup), trong khi vẫn giữ `poll` làm Interface lấy PCM theo ADR-0006 không? Cách đó có thay được `cancel_and_detach` không?
4. Nếu làm, đó có phải sửa ADR-0006 không, hay chỉ là chi tiết nội bộ của `workers/tts`?

## Đầu ra

- Câu trả lời dưới `## Answer`, kèm file:dòng làm bằng chứng.
- Đề xuất: làm hay không làm. Nếu làm, phác một ticket mới cho đợt sau, kèm rủi ro với `SpeechOutput` và `tests/tts_worker_runtime/`.

## Answer

1. **Không thấy đường đóng WS/actor bỏ quên một lease mà không cleanup.** Actor gọi `drain_speech_output` mỗi tick 1 ms (`crates/vela-server/src/session/actor/ingress.rs:157-164`); hàm này gọi `SpeechOutput::poll` liên tục cho tới khi hết event hoặc lỗi (`crates/vela-server/src/session/actor/delivery.rs:469-487`). Khi actor bị drop, `Drop` luôn gọi `speech_output.cancel()` (`crates/vela-server/src/session/actor/lifecycle.rs:134-156`); cancel lấy lease khỏi `active_worker`, gọi `cancel_and_detach`, rồi reset state của output (`crates/vela-server/src/session/speech_output/pacing.rs:3-30`). Barge-in cũng gọi cùng `speech_output.cancel()` (`crates/vela-server/src/session/actor/delivery.rs:665-678`). Tình huống còn lại là downstream writer/backpressure khiến `drain_speech_output` trả sớm trước khi poll, hoặc `SpeechOutput` chủ ý dừng poll ở high-water mark khi PCM đã xếp hàng (`crates/vela-server/src/session/actor/delivery.rs:469-472`, `crates/vela-server/src/session/speech_output/pacing.rs:68-77`, `crates/vela-server/src/workers/tts/tests.rs:203-220`). Đây là backpressure có chủ ý; test khóa hành vi không tính PCM đang chờ là stall. Nếu output bị hủy, đường cancel vẫn khởi động cleanup độc lập với actor.

2. **Không có pool/thread limit tường minh cho các thread detach.** Mỗi lần `cancel_and_detach` được gọi sẽ `thread::spawn` một thread chờ terminal event tối đa `cleanup_grace`, sau đó giải phóng lease hoặc quarantine slot/worker (`crates/vela-server/src/workers/tts/stream.rs:262-297`). Trên các call site hiện có, `SpeechOutput::cancel` dùng `active_worker.take()` nên mỗi lease chỉ detach một lần theo luồng bình thường; slot/worker bị giữ tới terminal hoặc quarantine (`crates/vela-server/src/session/speech_output/pacing.rs:3-10`, `crates/vela-server/src/workers/tts/stream.rs:288-296`). Do đó số thread đồng thời theo các luồng bình thường bị chặn gián tiếp bởi số worker cấu hình của mỗi runtime (`crates/vela-server/src/workers/tts/mod.rs:253-270`) và số lease đang tồn tại (`crates/vela-server/src/workers/tts/stream.rs:103-154`), nhưng không có giới hạn riêng cho thread và API không chống gọi detach lặp cùng lease. Không thấy vòng lặp production hiện tại gọi lặp trên cùng lease.

3. **Có thể giám sát deadline mà vẫn giữ API kéo PCM, nhưng điều đó chưa đủ để bỏ `cancel_and_detach`.** `poll` vừa đọc PCM/terminal event vừa phát hiện `TimedOut`/`CleanupTimedOut` (`crates/vela-server/src/workers/tts/stream.rs:194-249`), trong khi `cancel_and_detach` độc lập đọc cùng receiver để không làm actor/WS sở hữu việc cleanup (`crates/vela-server/src/workers/tts/stream.rs:262-297`). Supervisor không thể đọc receiver này để nhận terminal event mà không có nguy cơ lấy mất PCM khỏi `SpeechOutput`. Để thay detach thread, cần một kênh control/completion riêng hoặc một seam khác để runtime/supervisor nhận terminal ack và cập nhật state/quarantine, còn `poll` tiếp tục sở hữu PCM. Nếu chỉ thêm deadline polling, vẫn phải giữ một đường nền để thu terminal ack và giải phóng lease sau khi actor đã biến mất.

4. **Chưa cần đổi ADR-0006 nếu API kéo PCM giữ nguyên.** Ticket/spec nói TTS giữ mô hình kéo; tài liệu thiết kế ghi supervision của TTS ngoài phạm vi đợt này (`docs/adr/0182-workers-capacity-and-admission.md:78,265`, `docs/adr/0182-workers-capacity-and-admission.md:20`). Suy luận: thêm một seam nội bộ cho deadline/completion mà `SpeechOutput` vẫn gọi `poll` để lấy PCM không đổi hợp đồng kéo của ADR-0006; chỉ cần ADR nếu quyết định chuyển quyền sở hữu PCM/lifecycle ở mức kiến trúc.

**Đề xuất:** Chưa làm trong đợt này. Các đường lifecycle hiện có khởi động cleanup sau timeout, cancel, barge-in và actor drop; số detach đồng thời được chặn gián tiếp bởi worker slots trong các call site hiện tại. Không có regression tái hiện được để biện minh cho việc chia kênh PCM/control. Nếu telemetry sau này cho thấy detach-thread pressure đáng kể, tạo ticket riêng để tách terminal acknowledgement khỏi PCM, thêm `Supervised` cho deadline/quarantine và giữ nguyên `SpeechOutput::poll` làm chủ PCM. Rủi ro chính là thay đổi thứ tự/độ trễ PCM và mất event cuối khi hai consumer cạnh tranh; cần kiểm tra high-water backpressure, cancellation khi actor drop/barge-in và các test trong `workers/tts/tests.rs` cùng `session/speech_output/tests.rs`.

## Comments
