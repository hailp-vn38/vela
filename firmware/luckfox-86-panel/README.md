# Firmware Luckfox Pico 86 Panel 1408

Trợ lý giọng nói trên panel cảm ứng 720x720 (RV1106G3): nói "Alexa" hoặc chạm để nói, xem hội thoại, nghe trả lời. Viết bằng C11 + LVGL 9.2 (riêng bộ phát hiện từ đánh thức là C++), là một file thực thi tĩnh chạy trên hệ điều hành xuất xưởng, thay cho `86UI_demo`. Không nạp lại eMMC.

Tầng màn hình, cảm ứng, Wi-Fi lấy từ [luckfox-86-panel-ui](https://github.com/vienkmt/luckfox-86-panel-ui) (MIT), xem [THIRD_PARTY.md](THIRD_PARTY.md).

## Cài lên bo

Cần Docker, và bo cắm USB (`adb`) hoặc cùng mạng (SSH).

```bash
scripts/build-board.sh                     # tải thư viện, biên dịch chéo
scripts/build-music.sh                     # trình phát nhạc, bỏ qua cũng được
scripts/install.sh                         # qua ADB
scripts/install.sh --ssh 192.168.1.50      # hoặc qua SSH
```

Quay về giao diện gốc: `scripts/install.sh --restore-factory`.

Trên panel: **Cài đặt → Mạng** chọn Wi-Fi, **Cài đặt → Trợ lý** chạm Server để nhập địa chỉ `vela-server` (ví dụ `192.168.1.10:8000`), rồi nói "Alexa" hoặc chạm nút micro. Phía server:

- `server.bind` phải nghe trên mạng LAN và `server.public_ws_url` phải là địa chỉ `ws://` mà panel truy cập được, không phải `127.0.0.1`.
- Thiết bị cần được duyệt: tạo Device với **Device ID** hiện trong Cài đặt (MAC của `wlan0`), hoặc bật đăng ký bằng mã sáu chữ số. Xem [device-enrollment-and-admission](../../docs/guides/device-enrollment-and-admission.md).

## Kiểm tra lần đầu trên bo thật

Bản này mới chạy trên máy tính và trong container ARM giả lập, chưa chạy trên panel thật. Repo tham khảo không dùng micro, nên hãy thử micro trước (nói trong 3 giây rồi nghe lại):

```bash
adb shell '/etc/init.d/S99lvgl stop; arecord -f S16_LE -r 16000 -c 1 -d 3 /tmp/m.wav && aplay /tmp/m.wav; /etc/init.d/S99lvgl start'
```

- Báo lỗi định dạng hoặc số kênh: sửa tham số `arecord` trong `src/audio/pcm_board.c`.
- Tiếng nhỏ, im lặng hoặc lỗi khác: xem [docs/go-loi.md](docs/go-loi.md).

## Phát triển

```bash
scripts/build-sim.sh && ./build-sim/vela-panel    # cửa sổ SDL2, dùng micro và loa của máy
tests/run.sh                                      # test lõi thoại với server giả
```

| Tài liệu | Nội dung |
| --- | --- |
| [docs/huong-dan-su-dung.md](docs/huong-dan-su-dung.md) | cho người dùng: mọi tính năng, cách dùng, câu nói mẫu |
| [docs/phan-cung.md](docs/phan-cung.md) | thông số, bảng chân, đầu nối, nguồn, âm thanh, mạng, cảnh báo |
| [docs/kien-truc.md](docs/kien-truc.md) | các luồng, phiên thoại, âm thanh, hiển thị, dữ liệu lưu trên bo |
| [docs/am-thanh-song-cong.md](docs/am-thanh-song-cong.md) | thiết kế (chưa làm): thu và phát cùng lúc, khử vọng, đánh thức khi có nhạc |
| [docs/giao-dien.md](docs/giao-dien.md) | giao diện đã chốt: ảnh các màn, kích thước, màu, Orb, phần nào đã triển khai |
| [docs/tool-thiet-bi.md](docs/tool-thiet-bi.md) | tool để trợ lý điều khiển panel bằng giọng nói: danh sách, luồng gọi, chỗ dễ sai |
| [docs/phat-trien.md](docs/phat-trien.md) | môi trường, vòng lặp làm việc, biến môi trường, thêm màn, chụp màn hình bo |
| [docs/go-loi.md](docs/go-loi.md) | tra lỗi theo hiện tượng, cứu bo |

| Thư mục | Việc |
| --- | --- |
| `src/voice/` | giao thức, phiên thoại |
| `src/audio/` | từ đánh thức, micro và loa: Opus + thiết bị (`pcm_board.c`: arecord/aplay, `pcm_sim.c`: SDL) |
| `src/net/` | TCP, HTTP, WebSocket, thời tiết, tin tức, định danh thiết bị |
| `src/panel/` | lời nhắc, việc cần làm, hẹn giờ, âm lịch, bản tin sáng, lưới ghim, kho ảnh; không gọi LVGL |
| `src/ui/` | các màn, chia theo tính năng; chỉ luồng chính được gọi `lv_*`, đọc trạng thái qua `voice_get`/`voice_lines` |
| `src/platform/` | DRM, đèn nền, font, Wi-Fi, lưu cấu hình ở `/data` |

Giao thức: [websocket-protocol-v1](../../docs/reference/websocket-protocol-v1.md).

## Giới hạn

- Chỉ `ws://` và `http://`, chưa có TLS: dùng trong mạng LAN tin cậy.
- Chưa khử tiếng vọng (AEC), nên micro tắt khi loa đang phát. Muốn ngắt lời thì chạm nút.
- Phiên tự kết thúc sau 60 giây không ai nói, để micro không mở mãi.
- Từ đánh thức chỉ có "Alexa", model luyện bằng tiếng Anh: đọc kiểu Việt ("a lếch xa") thường không nhận. Chỉ nghe lúc rảnh, không ngắt lời được.
- Đặt lời nhắc bằng giọng nói cần server; đã đặt rồi thì panel tự reo, không cần mạng. Bo phải có giờ đúng: lắp pin CR1220 nếu hay mất điện cùng lúc mất mạng.
- Tự cập nhật qua mạng từ trang Firmware của web quản trị, nhưng phải chạy `scripts/install.sh` một lần trước đó. Xem [cập nhật](docs/phat-trien.md#phát-hành-bản-cập-nhật).
- Hệ điều hành xuất xưởng mở ADB qua mạng (cổng 5555) không cần xác thực và có mật khẩu root mặc định; firmware này không thay đổi điều đó.
