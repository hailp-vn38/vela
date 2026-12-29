# Cập nhật firmware

Admin tải bản build lên web và chọn bản cho từng thiết bị. Thiết bị **tự kéo** bản đó qua `/voice/ota/`, tự quyết định lúc cài, và quay về bản cũ nếu bản mới hỏng. Quyết định: [ADR 0190](../adr/0190-device-push-presence-and-firmware.md).

> **Chưa thử trên bo thật.** Xem [mục 9](#9-chưa-kiểm-chứng) trước khi dùng cho thiết bị đang chạy.

| Cách nạp | Dùng khi | ESP32 | Luckfox 86 Panel |
| --- | --- | --- | --- |
| Qua mạng (OTA) | hằng ngày | có, trừ bo flash 4 MB | có, sau khi chạy `install.sh` mới một lần |
| USB trên trình duyệt | bo mới, bo hỏng, bo 4 MB | có, Chrome hoặc Edge máy tính | không |
| USB/SSH từ máy tính | lần cài đầu, cứu bo | `esptool` | `scripts/install.sh`, [cứu bo](../../firmware/luckfox-86-panel/docs/go-loi.md#cứu-bo) |

## 1. Các bước

1. Build. ESP32 dùng `firmware-builder`; panel dùng `firmware/luckfox-86-panel/scripts/package.sh`. Cả hai sinh `manifest.json` cùng schema.
2. Studio → **Firmware**: thả các file build, gồm `manifest.json`.
3. Chọn "Cài lên thiết bị". Trang chỉ hiện thiết bị khớp bo. Nên thử một máy trước.
4. Theo dõi trạng thái ở trang Firmware hoặc trang chi tiết thiết bị.

Thiết bị phải đã đăng ký và có địa chỉ OTA trỏ về server này.

> `CONFIG_OTA_URL` của ESP32 mặc định trỏ tới server của nhà cung cấp. Bo chưa đổi địa chỉ sẽ nhận firmware từ đó. Đặt giá trị này thành server của bạn khi build.

App OTA của ESP32 không thay phân vùng `assets` (font, model từ đánh thức). Bản đổi `assets` phải nạp USB.

## 2. Bản phát hành

Mỗi bản là một thư mục `data/firmware/<release_id>/`, không có bảng riêng:

| File | Nội dung |
| --- | --- |
| `release.json` | Thông tin bản, server ghi khi chốt |
| `ota.bin`, `full.bin` | ESP32: ảnh ứng dụng, ảnh đầy đủ để nạp USB |
| `app.bin`, `music.bin` | Panel: `vela-panel`, `music-player` |

`release_id` là `<board_name>-<12 ký tự đầu của build_id>`. Server kiểm kích thước và SHA-256 từng file theo manifest; ESP32 kiểm thêm magic và chip. Sai một file thì bỏ cả bản. Mỗi file tối đa 32 MiB.

- **So bằng `build_id`, không so số phiên bản**, nên build lại cùng số vẫn cài được, và cài lại bản cũ cũng được. ESP32 dùng SHA-256 của ELF; panel dùng SHA-256 của danh sách hai file (`scripts/build-id.sh`).
- **Bo phải khớp cả `board_type` lẫn `board_name`.** Hai bo cùng chip vẫn có thể khác màn hình; chỉ server chặn được lỗi này.

Thư mục này không nằm trong bản sao lưu nào.

## 3. Trạng thái

```
admin chọn ─► waiting ─► downloading ─► installing ─► done
                 ▲                          │
                 └── báo build cũ, còn lượt ┤
                                            └── báo build cũ lần thứ 3 ─► failed
```

- `done`: lần gọi OTA sau báo đúng `build_id`.
- Tải đủ mà vẫn báo build cũ là một lần cài hỏng hoặc đã rollback. Ba lần thì `failed`, và server thôi mời bản đó.
- Đứt mạng giữa chừng không tính là cài hỏng. Mười lần không tải xong thì `failed` với lý do `download_failed`.
- Bo không khớp, không cập nhật qua mạng được, ảnh lớn hơn phân vùng, hoặc bản đã bị xóa cũng thành `failed` kèm lý do.
- Panel đang chờ cài hoặc đang chạy thử thì chưa tính là hỏng.

Trạng thái lưu ở bảng `device_firmware`.

## 4. Thiết bị hỏi và server trả

Thiết bị gửi trong request OTA:

```json
{
  "application": { "version": "0.1.0", "build_id": "7fdba3bc…" },
  "board": { "type": "luckfox-86-panel", "name": "luckfox-86-panel-1408" },
  "update": { "poll_seconds": 900, "build_id": "bản đang tải hoặc chờ cài, nếu có", "trial": true }
}
```

ESP32 gửi `application.elf_sha256` thay cho `build_id`, và `partition_table`. `trial` chỉ có khi panel đang chạy thử. Thiếu `poll_seconds` nghĩa là thiết bị chỉ hỏi khi khởi động.

Khi có bản chờ khác `build_id`, server trả:

```json
"firmware": {
  "version": "2.5.3",
  "url": "http://192.168.1.10:8000/voice/firmware/<ticket>/ota",
  "force": 1,
  "build_id": "8b629b16…",
  "files": [{ "kind": "app", "url": "…", "size": 3117756, "sha256": "…" }]
}
```

- ESP32 đọc `version`, `url`, `force`. `force` là **số 1**, không phải `true`. Panel đọc `build_id` và `files`.
- Địa chỉ gốc suy từ `server.public_ws_url` (`ws` thành `http`, `wss` thành `https`).
- `ticket` thay cho header vì hàm tải của ESP32 không gửi `Device-Id`. Nó đổi mỗi lần Admin chọn bản, và hết hiệu lực khi `done`, `failed` hoặc hủy.

## 5. API

| API | Việc |
| --- | --- |
| `GET /api/admin/firmware/releases` | Danh sách bản, kèm số thiết bị đang chạy |
| `PUT /api/admin/firmware/uploads/{id}/artifacts/{file}` | Tải từng file; gửi `manifest.json` cuối cùng để chốt |
| `GET /api/admin/firmware/releases/{id}/files/{kind}` | Tải về, dùng cho nạp USB |
| `DELETE /api/admin/firmware/releases/{id}` | Xóa; từ chối nếu có thiết bị đang chờ bản này |
| `GET /api/admin/firmware/devices` | Firmware của mọi thiết bị |
| `GET`, `PUT`, `DELETE /api/admin/devices/{device_id}/firmware` | Xem, chọn bản hoặc thử lại (`{"release_id"}`), hủy |
| `GET /voice/firmware/{ticket}/{kind}` | Thiết bị tải |

Mã: `services/firmware/`, `app/admin/firmware.rs`, `app/transport/firmware.rs`.

## 6. Nạp USB trên trình duyệt (ESP32)

- Cần HTTPS hoặc `localhost`. Studio mở bằng `http://<IP LAN>` thì nút bị khóa kèm lý do. Cách bật HTTPS: [triển khai](../operations/deployment.md#6-mạng-https-và-microphone).
- Trang kiểm chip của bo với chip của bản trước khi ghi.
- **Mặc định giữ cài đặt:** trang bỏ qua vùng NVS nên Wi-Fi và địa chỉ server còn nguyên. Ô "Xóa cài đặt" thì ghi cả file.

## 7. Thời điểm cài

| | ESP32 | Panel |
| --- | --- | --- |
| Hỏi bản mới | Khi khởi động và mỗi giờ lúc rảnh | Mỗi 15 phút, hoặc chạm ô "Cập nhật" |
| Cài | Ngay sau khi tải xong | Khi rảnh; chạm ô "Cập nhật" thì cài ngay |
| Quay về bản cũ | Rollback của bootloader | `S99lvgl` quay về bản trước nếu bản mới không chạy đủ 60 giây và gọi được server |

Chi tiết trên panel: [kiến trúc panel](../../firmware/luckfox-86-panel/docs/kien-truc.md#cập-nhật). `S99lvgl` không nằm trong gói cập nhật, nên mỗi panel phải chạy `install.sh` mới **một lần** qua USB hoặc SSH.

## 8. Bảo mật

SHA-256 chống file hỏng, **không** chống kẻ giả server, vì manifest và file đi cùng đường HTTP. Firmware chưa được ký. Mô hình này chỉ hợp với LAN tin cậy; trước khi mở ra Internet cần HTTPS, đóng ADB của panel và ký gói. Tải lên, chọn bản và xóa đều cần đăng nhập Admin và có audit.

## 9. Chưa kiểm chứng

- OTA trên bo ESP32 và panel thật. Trên panel cần xác nhận `/usr/lib` ghi được và `mv` thay file nguyên tử.
- Nạp USB với bo thật. Test mới chỉ phủ phần chọn vùng ghi và kiểm chip.
- Rollback của ESP32 với một bản cố tình crash.
