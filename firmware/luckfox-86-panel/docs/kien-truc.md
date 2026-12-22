# Kiến trúc firmware

Một tiến trình C11, liên kết tĩnh, cài ở `/usr/bin/t_s`. Hệ điều hành xuất xưởng giữ nguyên.

## Các luồng

| Luồng | Mã | Việc |
| --- | --- | --- |
| Chính | `src/ui/main.c` | LVGL: vẽ, cảm ứng, bộ đếm giờ. **Luồng duy nhất được gọi `lv_*`** |
| Phiên | `src/voice/session.c` | mạng và trình tự hội thoại |
| Thu | `src/audio/mic.c` | đọc `arecord`, nén Opus |
| Phát | `src/audio/speaker.c` | giải nén Opus, ghi vào `aplay` |
| Wi-Fi (hai luồng) | `src/platform/wifi.c` | một luồng quét và kết nối, một luồng ghi sự kiện của `wpa_supplicant` |

Giao diện và phần thoại chỉ gặp nhau ở `src/voice/voice.h`:

- Giao diện gọi `voice_tap()` khi người dùng chạm nút.
- Phần thoại ghi trạng thái vào `model.c` (có khóa) và tăng `voice_version()`.
- Màn hội thoại so phiên bản mỗi 50 ms, khác thì đọc lại bằng `voice_get()` và `voice_lines()`.

Nhờ vậy lõi thoại build và test được mà không cần LVGL (`-DPLATFORM=test`).

## Một phiên thoại

```
chạm ─► POST /voice/ota/ ─► WebSocket ─► hello ─► listen start (auto)
                                                     │
        ┌──────────── loa phát hết ◄─ tts stop ◄─────┤
        ▼                                            │
   LISTENING ── stt ──► THINKING ── tts start ──► SPEAKING
```

| Trạng thái | Micro | Chạm nút thì |
| --- | --- | --- |
| `VOICE_IDLE` | tắt | mở phiên |
| `VOICE_CONNECTING` | tắt | hủy |
| `VOICE_LISTENING` | gửi | kết thúc phiên |
| `VOICE_THINKING` | gửi | kết thúc phiên |
| `VOICE_SPEAKING` | tắt | ngắt lời: gửi `abort`, bỏ tiếng tới `tts stop`, rồi nghe tiếp |

- Địa chỉ WebSocket và token do phản hồi OTA cấp mỗi lần mở phiên. Thiết bị chưa được duyệt nhận mã sáu chữ số thay cho địa chỉ.
- Không ai nói trong 90 giây (`QUIET_LIMIT_S`) thì phiên tự kết thúc.
- `poll` chờ đồng thời socket và một pipe đánh thức. Nút chạm, gói micro mới và loa phát xong đều ghi vào pipe này.

Giao thức đầy đủ: [websocket-protocol-v1](../../../docs/reference/websocket-protocol-v1.md). Đăng ký thiết bị: [device-enrollment-and-admission](../../../docs/guides/device-enrollment-and-admission.md).

## Âm thanh

| | Thu | Phát |
| --- | --- | --- |
| Định dạng | 16 kHz mono, Opus 24 kbit/s | 24 kHz mono, Opus |
| Khung | 60 ms | 60 ms |
| Hàng đợi | 16 gói (khoảng 1 giây), đầy thì bỏ gói cũ nhất | 64 gói (khoảng 3,8 giây), đầy thì chặn luồng phiên |

- `pcm_board.c` chạy `arecord` và `aplay` làm tiến trình con, vì binary tĩnh không nạp được plugin ALSA của hệ thống. `pcm_sim.c` dùng SDL. Cả hai cùng cài đặt `pcm.h`.
- "Loa đã phát hết" nghĩa là đóng stdin của `aplay` rồi chờ nó thoát. Micro chỉ mở lại sau mốc này để không thu tiếng của chính panel.
- Loa chỉ mở sau khi `arecord` đã đóng (`mic_wait_closed()`), do phần cứng dùng chung xung nhịp. Xem [phan-cung.md](phan-cung.md#alsa).
- Gom 3 gói (180 ms) trước khi phát để chịu mạng rung.
- Pipe tới `aplay` thu nhỏ còn 4 KB. Pipe mặc định 64 KB làm trễ thêm khoảng 1,3 giây.

## Hiển thị

`src/platform/drm_disp.c` gọi thẳng ioctl DRM, không cần libdrm:

1. LVGL vẽ vào `shadow`, một ảnh trong RAM thường. Không vẽ thẳng vào bộ đệm DRM vì CPU đọc vùng đó rất chậm.
2. Hết khung thì chép vùng thay đổi của khung này và khung trước sang bộ đệm đang ẩn.
3. Đổi bộ đệm đúng lúc vsync, không xé hình.

Không mở được DRM thì `hal_board.c` dùng `/dev/fb0`.

## Dữ liệu lưu trên bo

| File | Nội dung | Mặc định |
| --- | --- | --- |
| `/data/voice_server` | địa chỉ server, `host` hoặc `host:cổng` | trống |
| `/data/voice_client_id` | UUID của thiết bị, tự tạo | – |
| `/data/volume` | âm lượng 0–100 | 60 |
| `/data/brightness` | độ sáng, phần trăm | 100 |
| `/data/idle_seconds` | số giây chờ trước màn chờ | 60 |
| `/data/wpa_supplicant.conf` | mạng Wi-Fi đã lưu, **có mật khẩu** | – |

Bản sim ghi vào `~/.vela_<tên>`. Ghi cấu hình qua `store_set_*` để có `fsync`, vì panel có thể bị cắt điện bất kỳ lúc nào.

Device ID gửi lên server là MAC của `wlan0`. Không đọc được MAC thì dùng UUID ở trên.

## Khởi động

`scripts/S99lvgl` thay bản cùng tên trong `/etc/init.d/`:

- Chạy `/usr/bin/t_s`, không có thì chạy `86UI_demo` của nhà sản xuất.
- Ứng dụng thoát thì ghi một dòng vào `/tmp/t_s.crash` rồi chạy lại sau 1 giây. Chết trong vòng 30 giây ba lần liên tiếp thì chờ 10 giây, từ sáu lần thì chờ 60 giây.
- Bản init trước lần cài đầu được giữ ở `/etc/S99lvgl.v1.bak`.
