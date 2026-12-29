# ADR 0187 — Tool trong hội thoại và MCP

Status: Chấp nhận, đang áp dụng.
Gom từ: 0011, 0026, 0029, 0053, 0056, 0059, 0060, 0069, 0078, 0148, 0157.

## Bối cảnh

LLM gọi tool từ bốn nguồn: builtin của server, Device MCP, System MCP và External MCP. Schema và kết quả từ bên ngoài là dữ liệu không tin cậy.

## Quyết định

### Catalog và route

1. Session Tool Catalog dựng một lần lúc admission và thêm tool của Device một lần khi discovery xong. Mỗi tên LLM thấy trỏ tới đúng một nguồn.
2. Builtin thắng khi trùng tên. Hai nguồn không phải builtin trùng tên thì cả hai bị loại.
3. Tool của Device giữ tên gốc đã làm sạch. Tool External có tiền tố `external.<server>.`.
4. Builtin không được cấp vẫn route tới một kết quả "disabled" cố định.

### Thực thi

5. Tool trong một vòng chạy tuần tự theo thứ tự của model. Mặc định tối đa 8 lần gọi mỗi vòng, 4 vòng mỗi lượt, tổng 30 giây (`conversation` trong cài đặt hệ thống).
6. Vượt số lần gọi, số vòng hoặc hết ngân sách trước khi bắt đầu lần gọi kế là lỗi của cả lượt. Lỗi của một tool thì thành kết quả `ok: false` và LLM trả lời tiếp.
7. Mọi kết quả có dạng `{"ok","code","content","truncated"}`.
8. Mọi tool bất đồng bộ dùng chung một chỗ spawn, hủy, deadline và nhận kết quả muộn. Hai ngoại lệ là tool Task (qua `job_mailbox`) và chuẩn bị đổi Template.
9. Hết giờ ở thao tác ghi là "không rõ kết quả", không phải thất bại. Không gọi lại `tools/call`.
10. Chỉ kết quả của Device MCP được đọc thẳng ra TTS.

### External MCP

11. Dùng `rmcp` qua Streamable HTTP. `rmcp` không biết database hay secret; chính sách mạng, credential, giới hạn và schema thuộc server.
12. Server MCP lỗi chỉ mất tool của nó. Voice vẫn chạy.
13. Tool chỉ được đưa ra khi Admin đã duyệt cho Agent, với đúng dấu vân tay của contract. `ExternalToolGuard` kiểm tra lại ngay trước khi gọi. Thêm quyền áp dụng cho session mới; thu hồi hoặc contract đổi thì chặn lần gọi mới và đóng session liên quan.
14. Schema chỉ nhận một tập con JSON Schema có giới hạn. Không cắt hay sửa schema; vượt thì loại server đó.
15. Cho phép HTTP và HTTPS, gồm cả LAN. `allowed_hosts` là danh sách tùy chọn. HTTPS luôn kiểm tra chứng chỉ, không theo redirect.

### Device MCP

16. Tool của Device không cần duyệt trước. Thiết bị đã được admit là ranh giới tin cậy.

## Lựa chọn đã loại

- Chạy song song tool: không quan sát được thứ tự tác dụng phụ.
- Thứ tự ưu tiên cố định giữa các nguồn: một Device có thể che tool quản trị bằng cách đặt trùng tên.

## Hệ quả

- HTTP tới MCP server gửi dữ liệu và credential không mã hóa; đây là lựa chọn của người vận hành.
- Tool chậm làm ngắn thời gian của tool sau trong cùng lượt.
