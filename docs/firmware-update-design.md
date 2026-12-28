# Thiết kế cập nhật firmware — tải lên web và nạp cho thiết bị

Trạng thái: Đã triển khai cả bốn bước, 2026-12-25. Chưa thử trên phần cứng thật, xem [mục 10](#10-chưa-kiểm-chứng).
Liên quan: [ADR 0008](adr/0008-trusted-lan-authentication.md), [ADR 0131](adr/0131-database-backup-export-and-transactional-import.md), [ADR 0145](adr/0145-device-push-channel-mqtt-wake-signal.md), [ADR 0176](adr/0176-news-for-devices.md), [ADR 0177](adr/0177-device-firmware-updates.md).

## 1. Phương án chọn

Thiết bị **tự kéo** firmware qua `/voice/ota/` đã có. Admin tải bản build lên web, chọn bản cho từng thiết bị, server trả bản đó ở lần thiết bị hỏi kế tiếp. Server quyết định cài gì, thiết bị quyết định lúc nào cài và tự quay về bản cũ nếu bản mới hỏng.

| Cách nạp | Dùng khi | ESP32 | Luckfox 86 Panel |
| --- | --- | --- | --- |
| Qua mạng (OTA) | hằng ngày | có, trừ bo flash 4 MB | có, sau khi chạy `install.sh` mới một lần |
| USB trên trình duyệt | bo mới, bo hỏng, bo 4 MB | Web Serial, dùng `esptool-js` | không làm |
| USB/SSH từ máy tính | lần cài đầu, cứu bo | `esptool` như hiện nay | `scripts/install.sh` như hiện nay |

Không nạp lại eMMC của panel qua web: ứng dụng chỉ là hai file chạy trên hệ điều hành xuất xưởng, và nạp eMMC sai thì phải mở máy để cứu. Vẫn theo [quy trình cứu bo](../firmware/luckfox-86-panel/docs/go-loi.md#cứu-bo).

### Phương án đã loại

| Phương án | Lý do loại |
| --- | --- |
| Server đẩy file qua WebSocket hoặc MQTT | Thiết bị rảnh không có WebSocket. MQTT là tính năng tùy chọn và chỉ mang tín hiệu (ADR 0145) |
| Server gọi tool `self.upgrade_firmware` | Chỉ chạy khi đang có phiên thoại, và không biết kết quả |
| Server SSH/ADB vào panel | Server phải giữ quyền root của mọi panel và phải nối được tới chúng |
| Kênh `stable`/`beta`, tự cập nhật hàng loạt | Chưa cần với số thiết bị hiện tại. Chọn từng thiết bị rồi áp dụng cho các máy cùng bo là đủ |

## 2. Trước khi làm

- **Server:** `/voice/ota/` luôn trả `firmware` rỗng. Thiết bị đã đăng ký gửi phiên bản, tên bo và bảng phân vùng, nhưng server bỏ qua.
- **ESP32:** đã có tải, ghi phân vùng OTA còn lại, khởi động lại và rollback của bootloader. Chỉ hỏi bản mới lúc khởi động.
- **Luckfox:** gửi phiên bản khi mở phiên thoại, chưa có mã cập nhật. `http.c` đọc trọn phản hồi vào RAM, `S99lvgl` chạy lại ứng dụng bị crash nhưng không quay về bản cũ.
- **nginx:** `client_max_body_size 32m`, đủ cho ảnh ESP32 đầy đủ hiện tại (khoảng 9 MB) và hai file của panel (khoảng 9 MB).

## 3. Bản phát hành

Một bản phát hành là một thư mục, không có bảng riêng trong database:

```
data/firmware/<release_id>/
  release.json     thông tin bản, server ghi khi chốt
  ota.bin          ESP32: ảnh ứng dụng
  full.bin         ESP32: ảnh đầy đủ, để nạp USB
  app.bin          panel: vela-panel
  music.bin        panel: music-player
```

`release_id` là `<board_name>-<12 ký tự đầu của build_id>`. `manifest.json` tải lên dùng đúng schema mà `firmware-builder` của ESP32 đang sinh. Panel thêm `scripts/package.sh` sinh cùng schema, với `artifacts` là `vela-panel` (kind `app`) và `music-player` (kind `music`).

Khi nhận, server kiểm tra:

1. Kích thước và SHA-256 từng file khớp manifest. Sai một file thì bỏ cả bản. Ghi vào thư mục tạm rồi mới đổi tên.
2. ESP32: magic `0xE9` ở đầu file và `0xABCD5432` ở byte 32, chip ở byte 12.
3. `build_id`: ESP32 lấy `app_elf_sha256` ở byte 176 của file, thiết bị cũng gửi giá trị này. Panel dùng SHA-256 của các dòng `<kind> <sha256>\n`, `app` trước rồi `music`, để bản chỉ đổi trình phát nhạc cũng là bản mới. `scripts/build-id.sh` tính cùng giá trị.

**So bằng `build_id`, không so số phiên bản.** Nhờ vậy build lại cùng số phiên bản vẫn cài được, và cài lại bản cũ hơn cũng được.

**Bo phải khớp cả `board_type` lẫn `board_name`.** Hai bản `bread-compact-wifi` và `bread-compact-wifi-128x64` cùng chip ESP32-S3 nên bootloader nhận cả hai, cài nhầm thì chạy được nhưng màn hình sai. Chỉ server chặn được lỗi này.

## 4. Server

### Dữ liệu

Một bảng mới:

```sql
-- What each Device reported about its firmware, and the release the Admin chose for it.
-- Releases themselves are directories under data/firmware, so release_id has no foreign key.
CREATE TABLE device_firmware (
    device_row_id INTEGER PRIMARY KEY REFERENCES devices(id) ON DELETE CASCADE,
    version TEXT,
    build_id TEXT,
    board_type TEXT,
    board_name TEXT,
    updatable INTEGER NOT NULL DEFAULT 0 CHECK (updatable IN (0, 1)),
    slot_size INTEGER,
    poll_seconds INTEGER,
    reported_at INTEGER,
    release_id TEXT,
    ticket TEXT UNIQUE,
    state TEXT CHECK (state IN ('waiting', 'downloading', 'installing', 'done', 'failed')),
    attempts INTEGER NOT NULL DEFAULT 0,
    error TEXT,
    updated_at INTEGER,
    CHECK ((release_id IS NULL) = (state IS NULL))
);
```

Bảng này không vào gói sao lưu `.json`, vì file firmware không nằm trong gói. Import file `.db` cũng bỏ qua bảng.

### Trạng thái

```
admin chọn ─► waiting ─► downloading ─► installing ─► done
                 ▲                          │
                 └── báo build cũ, còn lượt ┤
                                            └── báo build cũ lần thứ 3 ─► failed
```

- `downloading`: thiết bị bắt đầu tải bằng `ticket`. `installing`: server đã gửi hết file.
- `done`: lần gọi OTA sau báo đúng `build_id`.
- Báo build cũ sau khi đã tải đủ nghĩa là cài hỏng hoặc đã rollback: tăng `attempts`.
- **`failed` thì server thôi trả bản đó.** Thiếu bước này, bản hỏng gây vòng lặp vô hạn: cài, rollback, server lại đưa, lại cài.
- Bo không khớp, không cập nhật qua mạng được, ảnh lớn hơn phân vùng hoặc bản đã bị xóa cũng chuyển thành `failed`, kèm lý do.
- Panel tải xong còn chờ rảnh, nên gửi `update.build_id` (bản đang tải hoặc đang chờ cài). Còn gửi trường này thì chưa tính là cài hỏng.
- Đứt mạng giữa chừng không tính là cài hỏng, lần hỏi sau tải lại. Mười lần không tải xong thì `failed` với lý do `download_failed`, để thiết bị từ chối ảnh không tải lại mãi.
- Panel đang chạy thử bản mới gửi `update.trial: true`. Server giữ `installing` tới khi panel báo đã giữ bản đó.

### Thiết bị gửi

```json
{
  "application": { "version": "0.1.0", "build_id": "7fdba3bc…" },
  "board": { "type": "luckfox-86-panel", "name": "luckfox-86-panel-1408" },
  "update": { "poll_seconds": 900, "build_id": "bản đang tải hoặc chờ cài, nếu có" }
}
```

ESP32 gửi `application.elf_sha256` thay cho `build_id`, và `partition_table` để server biết có hai phân vùng OTA hay không. Panel thêm `update.trial: true` khi đang chạy thử. `poll_seconds` để web nói đúng khi nào thiết bị hỏi lại; thiếu nghĩa là chỉ hỏi khi khởi động.

### Phản hồi OTA

Khi có bản đang chờ và `build_id` khác:

```json
"firmware": {
  "version": "2.5.3",
  "url": "http://192.168.1.10:8000/voice/firmware/<ticket>/ota",
  "force": 1,
  "build_id": "8b629b16…",
  "files": [{ "kind": "app", "url": "…", "size": 3117756, "sha256": "…" }]
}
```

- ESP32 đọc `version`, `url`, `force`. `force` phải là **số 1**, không phải `true`, thì firmware hiện tại mới nhận.
- Panel đọc `build_id` và `files`.
- Không có bản chờ thì trả rỗng như hiện nay.
- Địa chỉ gốc lấy từ `server.public_ws_url` (`ws` thành `http`, `wss` thành `https`), không thêm cấu hình.

### API

| API | Việc |
| --- | --- |
| `GET /api/admin/firmware/releases` | danh sách bản, kèm số thiết bị đang chạy |
| `PUT /api/admin/firmware/uploads/{id}/artifacts/{file}` | tải từng file, `manifest.json` gửi cuối để chốt. Đúng giao thức `firmware-builder` đang dùng |
| `GET /api/admin/firmware/releases/{id}/files/{kind}` | tải về, cho trang nạp USB |
| `DELETE /api/admin/firmware/releases/{id}` | xóa, từ chối nếu có thiết bị đang chờ bản này |
| `GET /api/admin/firmware/devices` | firmware của mọi thiết bị |
| `GET` / `PUT` / `DELETE /api/admin/devices/{device_id}/firmware` | xem / chọn bản hoặc thử lại (`{"release_id"}`) / hủy |
| `GET /voice/firmware/{ticket}/{kind}` | thiết bị tải, luôn có `Content-Length` |

URL tải dùng `ticket` thay cho header, vì hàm tải của ESP32 không gửi `Device-Id`. Ticket cũng cho server biết thiết bị nào đang tải. Ticket đổi mỗi lần admin chọn bản và hết hiệu lực khi `done`, `failed` hoặc hủy.

Mã nằm ở `services/firmware/` (kho bản phát hành, trạng thái), `app/admin/firmware.rs` và `app/transport/firmware.rs`.

## 5. Web

**Trang Firmware**
- Thả các file build (gồm `manifest.json`) vào trang, có thanh tiến độ.
- Danh sách bản theo bo: phiên bản, `build_id` rút gọn, ngày, số thiết bị đang chạy.
- "Cài lên thiết bị": chỉ hiện thiết bị khớp bo, chọn từng máy hoặc tất cả. Gợi ý thử một máy trước.

**Trang chi tiết thiết bị**
- Phiên bản đang chạy, bản đang chờ, trạng thái, lỗi, nút Cài, Hủy, Thử lại.
- `waiting` nói rõ khi nào cài: "Sẽ cài khi thiết bị rảnh" hoặc "Sẽ cài khi khởi động lại thiết bị" với firmware ESP32 cũ.
- Bo không có hai phân vùng OTA thì chỉ hiện nút nạp USB.

**Nạp USB (ESP32)**
- Dùng `esptool-js` (Apache-2.0), chỉ tải khi mở hộp thoại. Kiểm tra chip của bo với chip của bản trước khi ghi.
- **Mặc định giữ cài đặt.** `merged-binary.bin` lấp vùng NVS bằng `0xFF`, ghi cả file sẽ xóa Wi-Fi và địa chỉ server. Trang đọc bảng phân vùng ở `0x8000` của file, rồi ghi hai đoạn trước và sau `nvs`. Ô "Xóa cài đặt" thì ghi cả file.
- Chỉ chạy trên Chrome hoặc Edge máy tính, qua HTTPS hoặc `localhost`. Studio mở bằng `http://<IP LAN>` thì nút bị khóa kèm lý do và link tải file. HTTPS đã có hướng dẫn qua Tailscale trong [triển khai](operations/deployment.md).

## 6. ESP32

Firmware đang có **cài được ngay khi khởi động lại**, không cần sửa, miễn là địa chỉ OTA trỏ về server này.

Bản mới thêm một việc: lúc rảnh, mỗi giờ hỏi lại một lần, có bản mới thì gọi `UpgradeFirmware()`.

> `CONFIG_OTA_URL` mặc định trỏ tới server của nhà cung cấp (`api.tenclass.net`). Bo chưa đổi địa chỉ sẽ nhận firmware từ đó. Bản build phải đặt giá trị này thành server của mình.

App OTA không thay phân vùng `assets` (font, model từ đánh thức). Bản nào đổi `assets` thì nạp USB ở v1.

## 7. Luckfox 86 Panel

### Hai bản trên bo

```
/usr/lib/vela/
  current            build_id đang chạy
  previous           build_id trước đó
  trial              số lần đã khởi động bản mới, có file này là đang thử
  staged             build_id đã tải xong, đang chờ rảnh
  <build_id>/vela-panel, music-player
```

`current` là file chữ, thay bằng ghi file tạm, `fsync`, `rename`. Mất điện lúc nào cũng còn một bản chạy được. Phân vùng gốc 6 GB nên thừa chỗ, chỉ giữ hai bản.

### Luồng cập nhật (`src/net/update.c`)

1. Mỗi 15 phút, hoặc khi chạm ô "Cập nhật" ở Hệ thống → Thiết bị, gọi `/voice/ota/`.
2. Tải thẳng ra file trong thư mục bản mới, vừa tải vừa tính SHA-256. Cần thêm hàm tải ra file cho `http.c`.
3. Đủ và đúng thì chờ rảnh: một phút không ai chạm, không có phiên thoại, không phát nhạc, không reo chuông, không có hẹn giờ đang đếm, không có lời nhắc trong 5 phút tới. Chạm ô "Cập nhật" lúc này thì cài ngay, bỏ qua một phút chờ.
4. Ghi `previous`, `trial`, `current`, rồi thoát. `S99lvgl` chạy bản mới.
5. Bản mới chạy đủ 60 giây **và** gọi OTA thành công thì xóa `trial`.

### Quay về bản cũ (`scripts/S99lvgl`)

Còn `trial` mà đã khởi động quá ba lần, hoặc 10 phút chưa xác nhận được (ứng dụng tự thoát với mã 75), thì đổi `current` về `previous`. Không ghi được `current` thì giữ nguyên cả hai bản và thử lại ở lần khởi động sau. Điều kiện gọi được OTA là để bắt cả lỗi bản mới làm hỏng mạng, khi đó không sửa từ xa được nữa.

`S99lvgl` không nằm trong gói cập nhật: nó là thứ cứu bản hỏng nên chỉ thay bằng `install.sh`. Mỗi panel phải chạy `install.sh` mới **một lần** qua USB hoặc SSH, sau đó cập nhật qua mạng.

## 8. Bảo mật

Giữ mô hình LAN tin cậy của ADR 0008. SHA-256 chống file hỏng, **không** chống kẻ giả server, vì cả manifest lẫn file đi cùng đường HTTP. Chưa ký firmware ở v1: panel còn mở ADB root không mật khẩu, nên ký chưa tăng an toàn thật. Trước khi đưa ra Internet cần HTTPS, đóng ADB và ký gói.

Tải lên, chọn bản và xóa đều cần đăng nhập admin và ghi audit.

## 9. Thứ tự làm và cách nghiệm thu

| Bước | Nội dung | Xong khi |
| --- | --- | --- |
| 1 | Server: kho bản, bảng, OTA, tải file. Web: trang Firmware và thẻ ở thiết bị | Một bo ESP32-S3 thật cài bản tải lên từ web sau khi khởi động lại; bản cố tình crash thì rollback và web báo `failed` |
| 2 | Luckfox: `package.sh`, `update.c`, `S99lvgl` hai bản, nút trên màn Thiết bị | Test với server giả: sai SHA, đứt mạng, crash ba lần, mất điện giữa lúc đổi. Sau đó thử trên panel thật |
| 3 | Nạp USB trên trình duyệt | Nạp bo ESP32-S3 và giữ được Wi-Fi; nạp được bo ESP32 4 MB |
| 4 | ESP32 hỏi bản mới mỗi giờ | Cài được mà không cần chạm vào bo |

Làm bước 1 trước vì không phải sửa firmware mà đã có đủ một vòng chạy thật.

## 10. Chưa kiểm chứng

- Chưa chạy trên bo ESP32 hay panel thật. Cột "Xong khi" ở trên là việc cần thử. Trên panel cần xác nhận `/usr/lib` ghi được và `mv` trên bo thay file nguyên tử.
- `esptool-js` chưa thử với bo. Test chỉ kiểm phần chọn vùng ghi và kiểm tra chip.
- Rollback của ESP32 đã bật trong cấu hình build, chưa thử với bản crash.
