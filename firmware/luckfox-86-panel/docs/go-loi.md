# Gỡ lỗi trên bo

## Xem gì trước

```bash
adb shell 'pidof vela-panel; cat /tmp/t_s.crash; tail -20 /tmp/t_s.log; tail -20 /tmp/wifi_events.log'
```

| File | Nội dung |
| --- | --- |
| `/tmp/t_s.crash` | giờ, mã thoát và thời gian đã chạy mỗi lần ứng dụng dừng |
| `/tmp/t_s.log` | lỗi của ứng dụng: thoại, âm thanh, lưu cấu hình, thời tiết |
| `/tmp/wifi_events.log` | sự kiện của `wpa_supplicant` kèm giờ |

Mã thoát 139 là SIGSEGV, 134 là SIGABRT. Muốn xem log trực tiếp thì [chạy tay](phat-trien.md#vòng-lặp-làm-việc).

## Theo hiện tượng

### Thoại

| Hiện tượng | Nguyên nhân và cách xử lý |
| --- | --- |
| "Không kết nối được tới server" | Thử `adb shell 'wget -O- http://<server>:8000/'`, có phản hồi bất kỳ là mạng thông. Nếu dùng tên miền thì đổi sang IP. `server.bind` phải nghe trên mạng LAN |
| "Không mở được kết nối thoại" dù bước trước đã qua | `server.public_ws_url` đang là `127.0.0.1` hoặc địa chỉ panel không tới được |
| "Server chưa cho phép thiết bị này" | Tạo Device với Device ID hiện trong Cài đặt |
| "Không thu được âm thanh từ micro" | `arecord` không mở được. Chạy tay lệnh thử trong [phan-cung.md](phan-cung.md#bộ-trộn-amixer) để xem lỗi |
| Thu được nhưng nhỏ hoặc im lặng | `ADC Mode` phải là `SingadcL`. Tăng `ADC ALC Left` hoặc `ADC Digital Left Volume` |
| Loa im lặng | Loa cắm ở J2 chưa, `cat /data/volume`, `DAC LINEOUT Volume`, còn `aplay` cũ giữ thiết bị không (`pidof aplay`) |
| Loa im lặng hoặc tiếng kém khi micro đang mở | Hai chiều khác tần số lấy mẫu, xem [phan-cung.md](phan-cung.md#alsa) |
| Panel tự trả lời chính mình | Micro mở lại trước khi loa phát hết. Kiểm tra `speaker_idle()` và cách đóng `aplay` |

### Màn hình và cảm ứng

| Hiện tượng | Nguyên nhân và cách xử lý |
| --- | --- |
| Chạm không ăn | `ls /dev/input/event0`. Không có thì xem `/etc/init.d/S25goodix` và `lsmod \| grep goodix`. Có thì xem dữ liệu thô: `hexdump -C /dev/input/event0` |
| Chụp `/dev/fb0` ra ảnh cũ hoặc đen | Ứng dụng dùng DRM, chụp bằng [SIGUSR1](phat-trien.md#chụp-màn-hình-và-giả-lập-chạm-trên-bo) |
| Chữ có dấu thành ô trống | Đang dùng `lv_font_montserrat_*` (chỉ có ASCII và ký hiệu). Dùng `FONT_*` |
| Ô nhập không thấy con trỏ, đổi màu viền không ăn | Theme đặt style cho trạng thái `FOCUSED`. Đặt style với `LV_STATE_FOCUSED`, xem `stage_input()` |
| Sự kiện vuốt không tới | Bỏ cờ `LV_OBJ_FLAG_GESTURE_BUBBLE` trên đúng object cần nhận |
| CPU cao dù màn đứng yên | Vòng lặp chính phải nghỉ ít nhất 2 ms mỗi lượt |

### Hệ thống và công cụ

| Hiện tượng | Nguyên nhân và cách xử lý |
| --- | --- |
| **Cài đặt → Thiết bị** ghi "Chỉ cài bằng dây" | Bản đang chạy không được cài theo cách có hai bản. Chạy `scripts/install.sh` |
| Web báo "cài không thành công" | Bản mới không sống được hoặc không gọi được server nên đã quay về bản cũ. Xem dòng "bỏ bản" trong `/tmp/t_s.crash` và lỗi trong `/tmp/t_s.log` |
| Web cứ báo đang cài dù panel đã tải xong | Panel chỉ cài lúc rảnh. Chạm "Cài bản mới" ở **Cài đặt → Thiết bị**. Ô đó ghi "Chờ panel rảnh" thì còn phiên thoại, nhạc, chuông, hẹn giờ đang đếm hoặc lời nhắc trong 5 phút tới |
| Giờ sai múi | glibc tĩnh không tự đọc `/etc/TZ`, `sysinfo_init()` làm việc này. Kiểm tra nội dung file |
| Giờ hiện `--:--` | Bo chưa có giờ từ NTP hoặc RTC. Kiểm tra mạng và pin CR1220 |
| Chương trình chạy nền chết khi thoát `adb shell` | Dùng `start-stop-daemon -S -b -m -p <pidfile>` như trong `scripts/S99lvgl` |
| `adb exec-out` báo `error: closed` | adbd của bo đời cũ. Ghi ra `/tmp` rồi `adb pull` |
| Relay không đóng, RS485 im lặng | Bo chỉ đang được cấp điện qua USB. Cần nguồn DC |
| Linker cảnh báo về `getaddrinfo` khi build bản bo | Bình thường với liên kết tĩnh |

## Cứu bo

Làm theo thứ tự, dừng khi bo chạy lại:

1. **ADB hoặc SSH vẫn vào được.** Trả về giao diện gốc. Cấu hình trong `/data` vẫn giữ:

   ```bash
   scripts/install.sh --restore-factory
   ```

2. **ADB và SSH không trả lời.** Cắm bộ chuyển USB–TTL vào [đầu nối debug](phan-cung.md#đầu-nối), 115200 8N1. Đăng nhập, hoặc gõ `fiq` rồi `ps`, `bt`, `kmsg` để xem, `reset` để khởi động lại.
3. **Không khởi động được.** Nạp lại hệ điều hành theo [wiki Luckfox](https://wiki.luckfox.com/Luckfox-Pico-RV1106/Getting-Started/Image-flashing). Vào được shell thì `reboot loader` đưa bo về chế độ nạp. Nạp lại có thể xóa `/data`.

Không xóa `/usr/bin/86UI_demo`: đó là giao diện dự phòng khi chưa cài bản nào, và dự án không giữ bản sao.
