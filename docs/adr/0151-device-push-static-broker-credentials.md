# ADR 0151 — Device Push dùng thông tin đăng nhập broker tĩnh

Status: Accepted, 2026-11-17.
Amends: [ADR 0145](0145-device-push-channel-mqtt-wake-signal.md), specifically its HMAC-derived credentials and broker HTTP authentication/ACL decisions; [ADR 0150](0150-device-presence-through-device-push-channel.md), specifically its per-Device Presence Beat ACL decision.
Spec: [device-push-static-credentials](../../.scratch/device-push-static-credentials/spec.md).

## Context

Device Push hiện yêu cầu Mosquitto chạy `mosquitto-go-auth`. Với mỗi client hoặc topic, plugin gọi lại server để hỏi quyền. Server sinh mật khẩu bằng HMAC từ một secret deployment. Vì thế broker phải truy cập được server, một yêu cầu không phù hợp với broker quản lý như HiveMQ Cloud và gây thêm cấu hình mạng khi server chạy native. Plugin cũng đã bị archive và không có sẵn qua Homebrew. Trong khi đó, client MQTT của server chỉ dùng TCP, không kết nối được broker yêu cầu TLS.

## Decisions

- **Người vận hành quản lý tài khoản và ACL trên broker.** Server dùng **Broker Service Login** được cấu hình để publish Wake Signal và subscribe Presence Beat. Device và Web Assistant dùng chung **Push Client Login**; các credential này được trả qua OTA và API web như trước.
- **Cấu hình sở hữu thông tin kết nối.** `[device_push]` nhận URL broker, hai username, endpoint MQTT cho client, endpoint WebSocket và hai mật khẩu bí mật lấy từ cấu hình. Hai tài khoản phải khác nhau. Khi tính năng bật, thiếu bất kỳ giá trị bắt buộc nào làm validation thất bại lúc khởi động.
- **Server hỗ trợ MQTT thường và TLS.** `mqtt://` hoặc URL không scheme dùng TCP; `mqtts://` bật TLS với xác thực chứng chỉ theo hostname. Không có chế độ bỏ qua kiểm tra chứng chỉ. Broker mất kết nối không làm server ngừng khởi động.
- **Không giữ cơ chế HMAC hoặc HTTP auth song song.** Bỏ `VOICE_DEVICE_PUSH_SECRET`, mật khẩu dẫn xuất, và các route `/mqtt/auth/*`. Nếu biến cũ còn được đặt, server cảnh báo và hướng dẫn hai biến mật khẩu mới.
- **Presence Beat được lọc tại server.** Do broker không còn ACL riêng theo Device, server chỉ nhận beat của Device vật lý đã đăng ký. Beat của Device chưa đăng ký, bị chặn hoặc Web Assistant bị bỏ qua; chỉ mục admission và loại Device được làm mới để phản ánh thay đổi.
- **Mosquitto dùng tài khoản tĩnh.** Docker dùng image Mosquitto chuẩn, `password_file` và `acl_file`. ACL wildcard phân biệt quyền của Broker Service Login và Push Client Login; mật khẩu chỉ được tạo vào secrets và password file, không đặt dạng rõ trong file cấu hình broker.
- **Giao thức client giữ nguyên.** Tên trường OTA `push`, topic, payload Wake Signal và Presence Beat không đổi. Firmware tiếp tục bật TLS theo endpoint cổng 8883. Web Assistant dùng nguyên endpoint `ws://`/`wss://` tuyệt đối hoặc proxy same-origin cho endpoint dạng đường dẫn.

## Phần của ADR 0145 và ADR 0150 bị sửa

| Quyết định trước | Quyết định hiện tại |
|---|---|
| ADR 0145: server sinh credential HMAC từ một deployment secret | Broker Service Login và Push Client Login được người vận hành cấu hình riêng |
| ADR 0145: broker gọi HTTP về server để xác thực client và hỏi ACL topic | Broker xác thực bằng tài khoản tĩnh; không còn `/mqtt/auth/*` |
| ADR 0150: ACL chỉ cho Device publish Presence Beat trên topic của chính nó | Push Client Login được ACL wildcard; server lọc beat theo trạng thái admission và loại Device |
| Client broker server chỉ kết nối TCP | Hỗ trợ `mqtt://` và TLS có xác thực chứng chỉ qua `mqtts://` |

Các phần còn lại của ADR 0145 và ADR 0150 vẫn hiệu lực, gồm topic và payload, ý nghĩa Wake Signal và Presence Beat, và quy tắc Device Presence.

## Considered Options

- **Giữ cả xác thực HMAC qua HTTP và credential tĩnh:** từ chối vì tạo hai chế độ cần vận hành và kiểm thử, đồng thời vẫn giữ phụ thuộc plugin.
- **Tạo credential riêng từng Device qua API broker:** từ chối vì cần tích hợp quản trị riêng cho từng nhà cung cấp broker và không còn là cấu hình đơn giản, có thể dùng với HiveMQ Cloud hoặc Mosquitto.
- **Thêm extension HiveMQ gọi lại `/mqtt/auth/*`:** từ chối vì broker vẫn phụ thuộc truy cập server và API xác thực dành riêng cho một nhà cung cấp.

## Consequences

- Server có thể chạy native và kết nối tới broker bên ngoài mà broker không cần kết nối ngược vào server. Broker quản lý hỗ trợ được nếu cung cấp MQTT/TLS và WebSocket/TLS.
- Credential của client dùng chung không chứng minh danh tính từng Device. Client có credential vẫn có thể đọc Wake Signal của Device khác, giả Presence Beat của Device đã đăng ký, hoặc chiếm `client_id` của Device khác. Wake Signal không chứa nội dung Reminder.
- Người vận hành giảm rủi ro bằng ACL giới hạn topic theo wildcard, lọc Presence Beat ở server và đổi `client_password` khi nghi credential bị lộ. Phân quyền riêng từng Device nằm ngoài phạm vi quyết định này.
- Broker password chỉ được chia sẻ giữa server và broker; client password được gửi qua OTA/API tới client. Cả hai phải được cấu hình an toàn và xoay vòng theo quy trình vận hành.
