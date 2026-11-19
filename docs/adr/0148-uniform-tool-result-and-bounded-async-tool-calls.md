# ADR 0148 — Một hình dạng ToolResult và mọi Tool Call bất đồng bộ đều bị chặn bởi Tool Execution Budget

## Status

Accepted — mở rộng ADR 0060. Triển khai theo `.scratch/tool-round-dispatch/` (ticket 01 đến 04); cho tới khi các ticket đó `resolved`, code còn hành vi cũ.

Sửa một phần bởi [ADR 0157](0157-session-tool-catalog-routes-every-tool-call.md) (Proposed, 2026-11-19): quyết định 5 không còn miễn cho Device MCP — Device Tool Call sẽ đi qua cùng seam bất đồng bộ. Hai ngoại lệ Task Suite và template switch giữ nguyên.

## Context

ADR 0060 đặt một Tool-round Executor chung cho Device MCP và External MCP. Từ đó executor đã nhận thêm ba nguồn: builtin phía server (Reminder, Memory, Wiki, Task Suite), System MCP, và builtin cục bộ của session (exit, template switch). Các nguồn mới được ghép vào bằng cách chép khuôn của External, nên ba điều sau không còn đúng cho mọi nguồn:

- **Hình dạng kết quả.** Lỗi External là `{"error":"<class>"}`; mọi lỗi khác là `{"ok":false,"code":…,"content":"","truncated":false}`. Kết quả của System MCP và builtin phía server bị bọc thành envelope MCP giả để đi qua bộ chuẩn hoá viết cho Device MCP, nên một kết quả phía server có thể bị nhận nhầm là direct response và đọc thẳng ra TTS.
- **Deadline.** Tool Execution Budget chỉ chặn việc bắt đầu call kế tiếp. Device, External và System tự áp budget làm deadline cho call; Wiki và Task Suite tự đọc budget còn lại; Memory và Reminder không có deadline nào ở tầng round.
- **Chủ sở hữu.** Mailbox hoàn tất chung nằm trong adapter External.

Thiết kế chi tiết: `docs/tool-round-dispatch-redesign.md`.

## Decision

1. **Một hình dạng ToolResult cho mọi nguồn trong executor chung.** Mọi ToolResult do Tool-round Executor ghi vào lịch sử là `{"ok":bool,"code":string|null,"content":string,"truncated":bool}`, sinh ở đúng một nơi. Lỗi External dùng hình dạng này; năm class lỗi của External Tool Call giữ nguyên tên và ý nghĩa. Task Suite giữ raw JSON của durable submission receipt qua `job_mailbox` theo runtime hiện tại ở ADR 0127; ticket 05 xác nhận đây là luồng riêng, không chuyển sang seam chung.

2. **Diễn giải nội dung kết quả là việc của adapter nguồn.** Nhận diện direct response, redact ảnh và chuẩn hoá text chỉ áp dụng cho kết quả từ Device MCP. Kết quả từ System MCP và builtin phía server chỉ bị cắt theo giới hạn ký tự; nội dung của chúng không bao giờ được đọc thẳng ra TTS.

3. **Mọi Tool Call bất đồng bộ đều có deadline lấy từ Tool Execution Budget.** Executor trao phần budget còn lại cho call sắp chạy; adapter chỉ được thu hẹp (`min` với giới hạn riêng), không được bỏ qua hay tự đọc lại. Hết deadline là tool-level failure theo ADR 0026: call nhận một ToolResult `ok:false` và round đi tiếp. Hết toàn bộ budget trước khi bắt đầu call kế vẫn là turn-level terminal failure như ADR 0060.

4. **Hết deadline ở một thao tác ghi nghĩa là không rõ kết quả, không phải thất bại.** Thao tác ghi phía server có thể vẫn hoàn thành sau deadline và không bị retry. Code trả về là `memory_outcome_unknown`, `reminder_outcome_unknown` (cùng ý với `submission_outcome_unknown` sẵn có của Task Suite). Kết quả này không bao giờ là Memory Receipt, và Agent không được nói thao tác đã có hiệu lực hay đã thất bại.

5. **Một chủ sở hữu cho call bất đồng bộ.** Việc spawn, huỷ theo turn, deadline, mailbox hoàn tất và nhận biết completion đến muộn nằm trong một module của executor. Adapter nguồn chỉ cung cấp kiểm tra capability và phần thực thi. Device MCP không spawn task nên không dùng module này, nhưng dùng chung hình dạng kết quả và đường hoàn tất. Hai ngoại lệ có chủ đích tự spawn và không đi qua `spawn_tool_call`: Task Suite (`job_mailbox`, ticket 05) và chuẩn bị template switch (`execute_template_switch`, deadline `admission_deadline` riêng của provider runtime, không phải Tool Call ra ngoài).

6. **Định danh đặt theo vai trò.** Hàm, kiểu, test và event log không mang tên firmware hay nhà cung cấp thiết bị; dùng `device_*`, `direct_response`, `action_response`. Chuỗi trên wire không thuộc phạm vi quy tắc này.

## Consequences

- LLM thấy lỗi External dưới hình dạng mới. Không có client nào ngoài server đọc khoá `error` cũ.
- Memory và Reminder có thể trả `*_outcome_unknown` ở nơi trước đây round treo cho tới khi turn bị huỷ. Prompt cần hướng dẫn Agent nói thật là chưa chắc thao tác đã xong.
- Định nghĩa **Tool Execution Budget** trong `CONTEXT.md` ("limiting the start of subsequent calls") phải được sửa khi ticket 03 hoàn thành: budget còn là trần deadline của mỗi call bất đồng bộ.
- Kết quả System MCP và builtin phía server không còn được chuẩn hoá NFC hay lọc ký tự điều khiển như bộ chuẩn hoá của Device; chúng chỉ bị cắt theo giới hạn ký tự.
- Tên Task Suite khi session không có `job_submit` trả `unknown_tool` theo hình dạng chung thay cho JSON `voice_rejection`.
- Thêm một nguồn tool mới chỉ cần một adapter và một nhánh `ToolTarget`; không cần sửa đường hoàn tất hay mailbox.
- Các bất biến của ADR 0029 và ADR 0060 không đổi: tuần tự theo thứ tự model, tối đa một call in-flight, không retry, completion muộn bị bỏ, cap và hết budget terminalize turn.
- ADR 0024 không đổi: module chung không log tham số hay nội dung kết quả.
