# ADR 0180 — Giao thức thoại v1 và Voice Session

Status: Chấp nhận, đang áp dụng.
Gom từ: 0002, 0004, 0005, 0007, 0013, 0015, 0016, 0019, 0020, 0021, 0022, 0032, 0033, 0034, 0035, 0036, 0037, 0038, 0052.

## Bối cảnh

Client là firmware và web nói cùng một giao thức WebSocket. Session phải chịu được mạng chập chờn, message sai và client nối lại mà không rò rỉ state.

## Quyết định

### Sở hữu state

1. Một WebSocket là một Voice Session. `SessionActor` là chủ duy nhất của state thay đổi; task khác gửi event vào mailbox.
2. Chỉ một writer gọi WebSocket send. Writer có ba làn: khẩn cấp, control, audio, xử lý theo thứ tự ưu tiên đó.
3. Effective Session Profile được chốt lúc admission và không đổi tới khi ngắt. Sửa Agent, Template, Provider hay MCP trên web chỉ tác động session mới. Đổi Template trong session là lệnh tường minh, có hiệu lực ở ranh giới lượt.
4. Client nối lại cùng Device ID: session mới khởi tạo xong audio runtime rồi mới thay session cũ. Khởi tạo lỗi thì đóng kết nối mới bằng 1011 và session cũ không bị ảnh hưởng. Dialogue trong RAM bắt đầu lại.

### Audio

5. Chỉ hỗ trợ Opus thô, protocol version 1. Uplink 16 kHz mono 60 ms, downlink 24 kHz mono 60 ms. Server kiểm tra chứ không thương lượng.
6. `opus2` với libopus bundled, liên kết tĩnh. Type của `opus2` không ra khỏi module audio.
7. Encoder downlink: VoIP, 32 kbps, VBR có ràng buộc, DTX/FEC tắt, complexity 10. Không mở ra config.
8. Decoder uplink sống theo session, không reset theo lượt thu, vì client giữ encoder liên tục.
9. Gói uplink trên 4.000 byte bị bỏ và session tiếp tục. Giới hạn frame của transport (`websocket.max_frame_bytes`, mặc định 65.536) là giới hạn khác, áp dụng cho cả JSON.

### Pha

10. Bốn pha: Ready, Listening, Processing, Speaking. Ready giữ kết nối nhưng không thu âm. Sau một lượt, manual về Ready, auto về Listening.
11. Hết giới hạn độ dài câu: auto tự kết thúc câu và xử lý; manual bỏ buffer và chờ `listen:start` mới.
12. Message hợp lệ nhưng sai pha được ghi log rồi bỏ qua. `abort` idempotent. Ngắt lời khi đang nói theo [ADR 0181](0181-turns-speech-output-and-barge-in.md).

### Lỗi và mã đóng

13. Trước hello: sai version, transport hoặc profile thì đóng 1002. Sau hello: message sai cấu trúc chỉ ghi log. Không có mã lỗi riêng trên wire, trừ các tính năng client đã bật và có frame kết quả (Direct Speech, Reminder).

    | Mã | Khi nào |
    | --- | --- |
    | 1001 | Server tắt, hoặc transport idle |
    | 1002 | Handshake sai |
    | 1008 | Vi phạm chính sách |
    | 1009 | Frame vượt giới hạn |
    | 1011 | Khởi tạo runtime hoặc worker hỏng |
    | 1013 | Quá tải |

14. Transport idle mặc định 300 giây, tính trên mọi frame hợp lệ hai chiều. Server không gửi ping mặc định; client có thể tự nối lại sớm hơn.

## Nguồn đối chiếu giao thức

Fixture được sinh từ firmware tham chiếu đã pin ở profile `voice-ws-v1-baseline`. Bản tham chiếu cho biết nguồn gốc của fixture, không giới hạn loại client được hỗ trợ.

## Hệ quả

- Thêm tính năng có state nghĩa là thêm event, không giữ tham chiếu tới session.
- Client muốn định dạng audio khác cần một protocol version mới.
