# Phát triển

## Môi trường

| Cần | macOS | Debian/Ubuntu | Dùng cho |
| --- | --- | --- | --- |
| cmake, trình biên dịch C và C++, python3 | `brew install cmake` | `sudo apt install cmake build-essential python3` | test |
| SDL2 | `brew install sdl2` | `sudo apt install libsdl2-dev` | bản sim |
| Docker | Docker Desktop hoặc OrbStack | `sudo apt install docker.io` | bản cho bo |
| adb | `brew install --cask android-platform-tools` | `sudo apt install adb` | cài, gỡ lỗi |

Mới thử trên macOS Apple Silicon. LVGL, Opus, TFLite Micro và bộ trích đặc trưng được `scripts/fetch-deps.sh` tải về theo commit ghim sẵn, các script build tự gọi.

Bản cho bo build bằng GCC ARM của Debian với `-static`, nên không cần SDK Luckfox và không phụ thuộc uClibc của bo.

## Vòng lặp làm việc

1. Test lõi thoại với server giả:

   ```bash
   tests/run.sh
   ```

2. Chạy trên máy tính, dùng micro và loa của máy:

   ```bash
   scripts/build-sim.sh && ./build-sim/vela-panel
   ```

3. Build cho bo:

   ```bash
   scripts/build-board.sh
   ```

4. Chạy thử trên bo mà không đổi bản đã cài. Cách này in được log, còn bản chạy qua `S99lvgl` bỏ hết đầu ra:

   ```bash
   adb push build-board/vela-panel /tmp/vela-panel
   ```

   ```bash
   adb shell '/etc/init.d/S99lvgl stop; chmod +x /tmp/vela-panel; /tmp/vela-panel'
   ```

   Thử xong bấm Ctrl+C rồi chạy lại bản đã cài:

   ```bash
   adb shell 'killall vela-panel; /etc/init.d/S99lvgl start'
   ```

5. Cài làm mặc định:

   ```bash
   scripts/install.sh
   ```

## Biến môi trường

| Biến | Bản | Tác dụng |
| --- | --- | --- |
| `VELA_SERVER=host:cổng` | mọi bản | thay địa chỉ server đã lưu |
| `VELA_OPEN=settings\|wifi\|server` | sim, bo | mở thẳng một màn |
| `VELA_WIFI_PW=1` | sim, bo | vào màn Wi-Fi là mở luôn ô mật khẩu |
| `VELA_DEVICE_ID` | sim, test | thay Device ID |
| `VELA_TAP=1` | sim | tự chạm nút lúc khởi động |
| `VELA_SHOT=f.raw` | sim | chụp màn hình rồi thoát |
| `VELA_SHOT_MS` | sim | chờ bao lâu mới chụp, mặc định 1500 |

Chụp một màn trên máy không có màn hình hoặc micro:

```bash
SDL_VIDEODRIVER=dummy SDL_AUDIODRIVER=dummy VELA_OPEN=settings VELA_SHOT=s.raw ./build-sim/vela-panel && tools/raw2png.py s.raw s.png
```

Thử cả phiên thoại mà không cần `vela-server`: chạy `python3 tests/mock_server.py 8000`, rồi mở sim với `VELA_SERVER=127.0.0.1:8000`. Server giả phát lại tiếng vừa nói. Chỉ lượt đầu tự kết thúc, từ lượt thứ hai phải chạm để ngắt lời.

Thử từ đánh thức với file ghi âm (WAV 16 kHz mono S16), in ra thời điểm nhận được và phần CPU đã dùng:

```bash
./build-test/test_wake_word ghi-am.wav
```

## Thêm một màn

1. Tạo `src/ui/<ten>.c`, cuối file khai báo `const screen_t screen_<ten> = { .title = "...", .create = create, .destroy = destroy };`.
2. Thêm tên vào dòng `extern` trong `src/ui/screens.h`.
3. Mở bằng `screen_open(&screen_<ten>)`. CMake gom file theo mẫu, nên chạy lại script build là đủ.

Quy tắc:

- Nội dung bắt đầu từ `y = STATUS_H` (52), phía trên là thanh trạng thái.
- `lv_timer` tự tạo thì xóa trong `destroy()`. Object do khung tự xóa.
- Chỉ luồng chính gọi `lv_*`. Việc chậm (mạng, đọc thiết bị) đặt ở luồng khác.
- Dùng `lbl`, `box`, `text_btn`, `icon_btn` trong `widgets.h` và màu trong `theme.h`.
- Chữ nhỏ nhất 20 px (`FONT_SMALL`). Chữ tràn thì rút gọn câu, không thu nhỏ font.

`server_screen.c` là ví dụ ngắn nhất. Font icon đã cắt gọn: chỉ dùng được các tên có trong `src/platform/icons_table.c`.

## Chụp màn hình và giả lập chạm trên bo

Ứng dụng dùng DRM nên `/dev/fb0` không phải ảnh đang hiện. Gửi `SIGUSR1` để ứng dụng tự ghi ảnh:

```bash
adb shell 'kill -USR1 $(pidof t_s); sleep 1' && adb pull /tmp/screen.raw . && tools/raw2png.py screen.raw screen.png
```

Chạm giả tại (360, 600) bằng cách ghi sự kiện vào driver cảm ứng:

```bash
python3 - <<'PY'
import struct
ev = lambda t, c, v: struct.pack("<IIHHi", 0, 0, t, c, v)
open("down.bin", "wb").write(ev(3, 0, 360) + ev(3, 1, 600) + ev(1, 330, 1) + ev(0, 0, 0))
open("up.bin", "wb").write(ev(1, 330, 0) + ev(0, 0, 0))
PY
adb push down.bin up.bin /tmp/
adb shell 'cat /tmp/down.bin > /dev/input/event0; sleep 0.2; cat /tmp/up.bin > /dev/input/event0'
```

## Hiệu năng

Số đo của luckfox-86-panel-ui trên bo thật, với ứng dụng của họ:

- Vẽ toàn màn liên tục với DRM và NEON: 48 khung/giây, 66–72 % CPU.
- Đứng yên: 3–5 % CPU. Cuộn danh sách dài: 46–50 khung/giây.

Mỗi khung phải xong trong 20,5 ms, nên để dưới 18 ms cho an toàn. Từ đó:

- Chỉ vẽ lại vùng thay đổi. Tránh hiệu ứng trượt hoặc mờ dần cả màn qua LVGL.
- Cần chuyển động toàn màn thì chụp sẵn thành ảnh rồi để driver DRM ghép. Repo tham khảo có mẫu ở `ui/docs/PLAYBOOK.md`, mục 7.1.
- Opus chạy chung một nhân với giao diện: đo CPU trên bo trước khi tăng `OPUS_SET_COMPLEXITY`.
