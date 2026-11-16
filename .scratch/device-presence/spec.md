# Device Presence: trạng thái kết nối thật của Device

Status: ready-for-human

Liên quan: [ADR 0145](../../docs/adr/0145-device-push-channel-mqtt-wake-signal.md) (Device Push Channel), [ADR 0020](../../docs/adr/0020-transport-idle-activity.md), spec [device-push-wake](../device-push-wake/spec.md). Quyết định của tính năng này sẽ được ghi thành ADR 0150 trong ticket 01.

## Problem Statement

Admin nhìn danh sách Device và thấy nhãn "online" trên mọi Device đang được cho phép, kể cả Device đã rút điện. Nhãn đó lấy từ cờ `enabled`, tức cấu hình Device Admission, không phải kết nối.

Trang chi tiết Device có `ws_online`, nhưng giá trị này chỉ đúng khi Device đang trong một Voice Session. Device vật lý lúc rảnh không giữ WebSocket: nó nối Device Push Channel và chỉ mở Voice Session khi có wake word hoặc Wake Signal. Một Device khoẻ mạnh vì vậy hiện "offline" gần như cả ngày, và Admin không phân biệt được Device đang chờ với Device đã mất mạng.

Trường "thấy lần cuối" có trong giao diện nhưng luôn rỗng. Khi một Reminder không phát, Admin không biết Device có đang nhận được Wake Signal hay không.

## Solution

Server có một nguồn duy nhất trả lời "Device này đang ở trạng thái kết nối nào", gọi là **Device Presence**, với bốn giá trị:

| Giá trị | Nghĩa | Nhãn giao diện |
|---|---|---|
| `in_session` | Đang có Voice Session | Đang trong phiên |
| `reachable` | Không có phiên, nhưng Device vừa báo còn nối Device Push Channel | Sẵn sàng |
| `offline` | Device từng báo nhịp, nay đã im quá cửa sổ cho phép | Mất kết nối |
| `unknown` | Server không có căn cứ: firmware cũ, Device Push tắt, hoặc server vừa khởi động | Chưa rõ |

Mọi giá trị đi kèm `last_seen_at`, mốc gần nhất server nhận được bất kỳ tín hiệu nào từ Device, và mốc này còn sau khi server khởi động lại.

Device báo còn sống bằng **Presence Beat**: một bản tin nhỏ gửi định kỳ qua Device Push Channel, trên một topic riêng của Device. Trước khi ngắt kênh để mở Voice Session, Device gửi một bản tin `paused`.

Danh sách Device và trang chi tiết cùng hiển thị Device Presence. Cờ `enabled` được gọi đúng tên là admission và không còn mang nhãn online/offline.

## User Stories

1. As an Admin, I want thấy Device nào đang sẵn sàng ngay trên danh sách, so that tôi không phải mở từng Device để kiểm tra.
2. As an Admin, I want phân biệt "đang trong phiên" với "sẵn sàng", so that tôi biết Device đang được dùng hay đang chờ.
3. As an Admin, I want Device rút điện chuyển sang "mất kết nối" trong vài phút, so that tôi phát hiện sự cố mà không cần người dùng báo.
4. As an Admin, I want thấy "thấy lần cuối" bằng thời điểm thật, so that tôi biết Device im từ bao giờ.
5. As an Admin, I want "thấy lần cuối" còn nguyên sau khi server khởi động lại, so that bảo trì server không xoá dấu vết.
6. As an Admin, I want Device chạy firmware cũ hiện "chưa rõ" chứ không phải "mất kết nối", so that tôi không đi xử lý một sự cố không có thật.
7. As an Admin, I want trạng thái cho phép/chặn hiển thị tách khỏi trạng thái kết nối, so that tôi không nhầm cấu hình với thực tế.
8. As an Admin, I want lọc danh sách theo cho phép/chặn vẫn hoạt động như hiện nay, so that thói quen quản trị không đổi.
9. As an Admin, I want nút Direct Speech trên trang chi tiết vẫn chỉ bật khi Device đang trong phiên và hỗ trợ, so that hành vi hiện có giữ nguyên.
10. As an Admin, I want biết Reminder sắp đến hạn sẽ tới một Device đang sẵn sàng hay đang mất kết nối, so that tôi đoán được lời nhắc có phát đúng giờ.
11. As an Admin, I want Device vừa đóng phiên không nhấp nháy "mất kết nối" trong lúc nó nối lại Device Push Channel, so that giao diện không báo động giả.
12. As an Admin, I want giao diện hiển thị nhãn chung cho một giá trị presence lạ, so that nâng cấp server trước web không làm vỡ trang.
13. As a người dùng Device, I want Device vẫn khởi động và trò chuyện bình thường khi không gửi được Presence Beat, so that tính năng theo dõi không ảnh hưởng tới thoại.
14. As a người dùng Device, I want Presence Beat không làm chậm việc mở phiên khi tôi gọi wake word, so that Device phản hồi nhanh như cũ.
15. As a chủ Device, I want Device chỉ ghi được lên topic presence của chính nó, so that Device khác không giả mạo trạng thái của Device tôi.
16. As a chủ Device, I want Presence Beat không mang nội dung riêng tư, so that broker không biết gì ngoài việc Device còn sống.
17. As a chủ Device, I want Device vẫn không ghi được lên topic `signal`, so that một Device bị chiếm quyền không đánh thức được Device khác.
18. As a người vận hành, I want đặt chu kỳ Presence Beat trong cấu hình, so that tôi cân bằng độ nhạy với lưu lượng.
19. As a người vận hành, I want tắt Presence Beat mà vẫn giữ Wake Signal, so that tôi gỡ được tính năng mới khi có sự cố.
20. As a người vận hành, I want server mất kết nối broker thì Device chuyển về "chưa rõ" chứ không phải "mất kết nối", so that sự cố broker không bị đọc thành sự cố của cả đội Device.
21. As a người vận hành, I want deployment không bật Device Push vẫn có `in_session` và "thấy lần cuối", so that cài đặt tối thiểu cũng được lợi.
22. As a người vận hành, I want việc ghi "thấy lần cuối" không tạo một lần ghi SQLite cho mỗi nhịp, so that database không chịu tải theo số Device.
23. As a nhà phát triển firmware, I want thông tin presence nằm trong khối `push` của OTA, so that tôi không cấu hình tay và firmware cũ bỏ qua được.
24. As a nhà phát triển firmware, I want server cũ không trả thông tin presence thì firmware không gửi gì, so that tôi nâng cấp firmware trước server.
25. As a nhà phát triển firmware, I want Presence Beat dùng được với lớp MQTT hiện có của bo Wi-Fi lẫn modem, so that tôi không phải sửa thư viện mạng.
26. As a nhà phát triển server, I want một module duy nhất định nghĩa Device Presence, so that Admin API, scheduler và giao diện không tự suy diễn mỗi nơi một kiểu.
27. As a nhà phát triển server, I want test quy tắc presence mà không cần broker hay đồng hồ thật, so that test nhanh và ổn định.
28. As a nhà phát triển web, I want một module duy nhất dịch presence ra nhãn và màu, so that danh sách và trang chi tiết luôn khớp nhau.

## Implementation Decisions

### Module `DevicePresence` (mới, phía server)

- Một module sâu sở hữu định nghĩa Device Presence. Interface gồm hai việc:
  - ghi nhận một tín hiệu về một Device: phiên mở, phiên đóng, Device gọi OTA, Presence Beat, `paused`, mất hoặc có lại nguồn nhịp;
  - trả presence của một tập Device (`state`, `last_seen_at`), dùng chung cho đọc một Device và đọc danh sách.
- Ẩn bên trong: quy tắc ưu tiên giữa các tín hiệu, cửa sổ sống, việc lưu và giới hạn tần suất ghi, hành vi sau khi server khởi động lại.
- `ActiveDeviceSessions` giữ nguyên vai trò định tuyến sự kiện tới phiên đang mở. Nó báo phiên mở và đóng cho `DevicePresence`; `reminder_scheduler` tiếp tục hỏi nó về phiên sẵn sàng.
- Module luôn được dựng, kể cả khi Device Push tắt.

### Quy tắc presence

- Mỗi tín hiệu nhận từ Device (Presence Beat, `paused`, phiên đóng) gia hạn "còn sống tới" thêm một **cửa sổ sống** bằng 2,5 lần chu kỳ Presence Beat.
- Trạng thái được tính lúc đọc, theo thứ tự:
  1. có Voice Session đã đăng ký → `in_session`;
  2. còn trong cửa sổ sống → `reachable`;
  3. Device từng gửi Presence Beat (kể cả trước lần khởi động này) và nguồn nhịp đang hoạt động → `offline`;
  4. còn lại → `unknown`.
- Nguồn nhịp coi là không hoạt động khi Device Push tắt, khi client broker của server đang mất kết nối, và trong một cửa sổ sống đầu tiên sau khi server khởi động hoặc nối lại broker. Trong các khoảng đó bước 3 trả `unknown`.
- Không dùng đồng hồ của Device: mọi mốc thời gian là lúc server nhận tín hiệu.
- Web Assistant Device chỉ có `in_session` hoặc `unknown`; không có `reachable` trong phạm vi này.
- Đồng hồ được truyền vào module để test điều khiển thời gian.

### Lưu trữ

- Thêm hai cột nullable trên `devices`: `last_seen_at` và `last_beat_at` (Unix mili giây). Một migration, không có bảng mới.
- Ghi tối đa một lần mỗi 5 phút cho mỗi Device với các tín hiệu nhịp lặp lại, và ghi ngay khi phiên đóng. Beat đầu tiên phải ghi bền `last_beat_at` ngay cả khi một lần ghi OTA vừa cập nhật `last_seen_at`; marker này cần còn sau khi server khởi động lại. Các beat sau tiếp tục theo giới hạn 5 phút. Ghi lỗi chỉ ghi log, không ảnh hưởng luồng gọi.
- Việc ghi `last_seen_at` không tăng `revision` của Device và không sinh audit.
- Backup và import mang theo hai cột mới.
- Seam lưu trữ có hai adapter: SQLite và bản trong bộ nhớ cho test.

### Admin API

- `GET` danh sách Device và `GET` một Device cùng trả khối `presence`: `state` (một trong bốn giá trị trên) và `last_seen_at` (số hoặc `null`).
- `ws_online` giữ lại trên `GET` một Device, bằng đúng `state == "in_session"`. `direct_tts_supported` không đổi.
- Không thêm lọc hay sắp xếp theo presence: danh sách phân trang ở SQLite, còn presence nằm trong bộ nhớ.

### Presence Beat qua Device Push Channel

- Topic Device→server: `vela/v1/devices/{device_key}/presence`, không retained.
- Payload JSON: `v` (hiện là 1) và `type`, là `"beat"` hoặc `"paused"`. Không có trường nào khác. Server bỏ qua bản tin sai phiên bản hoặc sai loại.
- Device gửi `beat` (QoS 0) ngay sau khi subscribe xong và sau mỗi chu kỳ. Device gửi `paused` (QoS 1) trước khi chủ động ngắt kênh để mở Voice Session; gửi không được thì vẫn ngắt.
- Module `device_push` sở hữu quy ước mới: tên topic presence, giải mã payload, và ánh xạ Device Key về Device. Ánh xạ là một chỉ mục trong bộ nhớ dựng từ bảng `devices`, dựng lại khi gặp Device Key lạ, có giới hạn tần suất.
- Client broker của server subscribe `vela/v1/devices/+/presence` sau mỗi lần nối lại, và báo cho `DevicePresence` cả lúc mất lẫn lúc có lại kết nối broker.
- Seam publish hiện có của `device_push` mở rộng thành seam client broker; adapter test ghi nhận bản tin gửi đi và cho phép bơm bản tin đến.

### Phân quyền broker

- Device được ghi lên topic presence của chính Device Key đó. Quyền đọc và subscribe của Device vẫn chỉ gồm topic `signal` của nó.
- Tài khoản dịch vụ được subscribe `vela/v1/devices/+/presence` và đọc mọi topic presence hợp lệ; quyền ghi vẫn chỉ gồm các topic `signal`.
- Điều này sửa quyết định "Device không publish được lên bất kỳ topic nào" của ADR 0145, và đưa "kênh Device→server qua MQTT" ra khỏi phần ngoài phạm vi của spec device-push-wake. ADR 0150 ghi lại thay đổi.

### Phản hồi OTA và cấu hình

- Khối `push` có thêm khối con tuỳ chọn `presence` gồm `topic` và `interval` (giây). Firmware cũ bỏ qua khoá lạ.
- Cấu hình `[device_push]` thêm `presence_interval_seconds`, mặc định 60. Giá trị 0 tắt Presence Beat: OTA không trả khối con, server không subscribe. Giá trị khác 0 phải từ 15 trở lên, nếu không validation thất bại lúc khởi động.
- Lần Device gọi OTA được ghi nhận như một tín hiệu cập nhật `last_seen_at`.

### Firmware

- `DevicePushChannel` đọc khối con `presence` vào vùng cấu hình `push`; khối con vắng mặt thì xoá giá trị cũ và không gửi gì.
- Gửi `beat` sau khi subscribe thành công và theo chu kỳ, dùng `Publish` sẵn có của lớp MQTT. Gửi `paused` trong đường dừng kênh do mở Voice Session.
- Presence Beat không được trì hoãn việc mở phiên: `paused` có thời gian chờ ngắn và bị bỏ qua khi hết giờ.
- Quyết định "khi nào gửi gì" nằm trong một header thuần để test trên host, theo mẫu `wake_signal.h`.

### Admin web

- Một module `devicePresence` dịch khối `presence` thành nhãn, màu và chuỗi "thấy lần cuối". Giá trị lạ dùng nhãn "chưa rõ".
- `Device.status` (đang suy ra từ `enabled`) đổi tên thành `admission` với giá trị `enabled`/`blocked`. Bộ lọc danh sách dùng trường mới, hành vi không đổi.
- Thẻ Device trên danh sách, thẻ Device trong trang Agent và trang chi tiết hiển thị presence cùng "thấy lần cuối".
- Trang chi tiết dùng `presence.state` thay cho `ws_online`. Điều kiện bật Direct Speech giữ nguyên.

## Testing Decisions

- Test kiểm hành vi nhìn thấy từ bên ngoài: phản hồi Admin API, quyết định cho phép hoặc từ chối của broker, phản hồi OTA, và trạng thái mà `DevicePresence` trả về sau một chuỗi tín hiệu. Không kiểm cấu trúc nội bộ.
- Quy tắc presence: test ở interface của `DevicePresence` với đồng hồ giả và adapter lưu trữ trong bộ nhớ. Bao gồm: phiên mở và đóng; nhịp gia hạn; hết cửa sổ thì `offline`; Device chưa từng gửi nhịp thì `unknown`; khởi động lại không trả `offline` trước khi hết một cửa sổ; mất broker thì `unknown`; `paused` rồi mở phiên; `paused` rồi im.
- Admin API: danh sách và chi tiết trả cùng một `presence` cho cùng Device; `ws_online` khớp `in_session`. Prior art: test Device của Admin API và test phiên Device đang hoạt động.
- Phân quyền: Device ghi được topic presence của mình, không ghi được của Device khác hay topic `signal`; tài khoản dịch vụ subscribe được wildcard presence. Prior art: test `mqtt_auth` hiện có.
- OTA: có khối con `presence` khi bật; không có khi chu kỳ bằng 0, khi Device Push tắt, hoặc khi Device chưa đăng ký.
- Client broker: bơm bản tin presence qua adapter test và kiểm trạng thái ở Admin API; bản tin sai phiên bản, sai loại hoặc từ Device Key lạ bị bỏ qua.
- Lưu trữ: `last_seen_at` còn sau khi dựng lại module từ cùng database; nhiều nhịp liên tiếp không sinh nhiều lần ghi.
- Web: test module `devicePresence` cho cả bốn giá trị và giá trị lạ; test thẻ Device và trang chi tiết theo mẫu test hiện có.
- Firmware: test host cho header quyết định; build thật; log phần cứng thật trong ticket nghiệm thu.
- Mọi test server chạy qua `scripts/agent-test.sh`, test mục tiêu trước rồi mới toàn workspace.

## Out of Scope

- Cập nhật presence trực tiếp trên giao diện (SSE). Giao diện đọc presence khi tải và khi làm mới.
- Lọc, sắp xếp hoặc đếm Device theo presence.
- Last Will của MQTT: lớp `Mqtt` của firmware không có will và không có cờ retained.
- `reachable` cho Web Assistant Device.
- Dùng presence để đổi hành vi của `reminder_scheduler` hoặc thứ tự gửi Wake Signal.
- Lịch sử presence, biểu đồ uptime, cảnh báo khi Device mất kết nối.
- Phát hiện Device đang Deep Sleep.

## Further Notes

- Độ trễ phát hiện mất kết nối là 2,5 chu kỳ: 150 giây với mặc định 60 giây.
- Mỗi Presence Beat làm broker gọi HTTP về server một lần để kiểm quyền ghi, vì `auth_opt_cache` đang tắt. Với mặc định, đó là một lần kiểm mỗi phút cho mỗi Device. Ticket 04 đo tải này trên broker thật và ghi kết quả.
- Điểm chưa kiểm chứng: mã `acc` mà `mosquitto-go-auth` gửi cho subscribe có wildcard của tài khoản dịch vụ. Ticket 03 xác nhận theo tài liệu plugin.
- Thứ tự ticket: 01 → 02 và 03 song song; 04 sau 01 và 03; 05 sau 03; 06 sau cùng.

## Comments

- 2026-11-16 — Implementation is integrated on `feat/device-presence` at `338a2d17`. Tickets 01, 03, and 04 are resolved; tickets 02, 05, and 06 remain `ready-for-human` for browser and physical-device acceptance.
- Browser acceptance for the in-session and never-connected states is `NOT_RUN` (ticket 02). Wake-word-to-WebSocket timing and the full hardware acceptance sequence are `NOT_RUN` (tickets 05–06).
- The `scripts/agent-test.sh package vela-server` gate failed after 463s in the unchanged transcript archive test `a_full_archive_queue_drops_one_record_and_never_the_turn`; its targeted wrapper rerun reproduced the same panic. Ticket-specific targets and `scripts/agent-test.sh check vela-server` passed. No transcript harness changes were made.
- Clarification from review: the initial Beat marker is persisted even if a recent OTA write occurred within five minutes. This is the explicit exception needed to preserve “has ever sent a Beat” across restart; repeated Beat writes remain throttled to once per five minutes.
