# Phát triển

## Môi trường

| Cần | macOS | Debian/Ubuntu | Dùng cho |
| --- | --- | --- | --- |
| cmake, trình biên dịch C và C++, python3 | `brew install cmake` | `sudo apt install cmake build-essential python3` | test |
| SDL2 | `brew install sdl2` | `sudo apt install libsdl2-dev` | bản sim |
| Docker | Docker Desktop hoặc OrbStack | `sudo apt install docker.io` | bản cho bo |
| adb | `brew install --cask android-platform-tools` | `sudo apt install adb` | cài, gỡ lỗi |

Mới thử trên macOS Apple Silicon. LVGL, Opus, TFLite Micro, bộ trích đặc trưng và CivetWeb được `scripts/fetch-deps.sh` tải về theo commit ghim sẵn, các script build tự gọi.

Bản cho bo build bằng GCC ARM của Debian với `-static`, nên không cần SDK Luckfox và không phụ thuộc uClibc của bo.

## Vòng lặp làm việc

1. Test lõi thoại với server giả. Trên Linux (và CI) có thêm test `pcm_board.c`, `wifi.c` và `wifi_board.c` với `aplay`, `arecord`, `wpa_cli` giả:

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

4. Chạy thử trên bo mà không đổi bản đã cài. Cách này in log ra ngay, còn bản chạy qua `S99lvgl` ghi vào `/tmp/t_s.log`:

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
| `VELA_METEO=máy:cổng` | mọi bản | gọi máy này thay cho Open-Meteo, để thử mất mạng hoặc số liệu giả |
| `VELA_MUSIC_PLAYER=đường dẫn` | mọi bản | chạy file này thay cho `music-player`, ví dụ `tests/fake_music_player.py` khi không có mạng |
| `VELA_OPEN=music\|music-search\|music-explore\|music-lyrics\|speaker\|settings\|system\|wifi\|web\|server\|setup\|apps\|pins\|pick\|weather\|briefing\|news\|place\|timer\|calendar\|reminder\|todo` | sim, bo | mở thẳng một màn |
| `PANEL_WEB_PORT=8090` | mọi bản | cổng của trang web; trên sim mặc định 8080, mở bằng `http://localhost:8080` |
| `VELA_WIFI_PW=1` | sim, bo | vào màn Wi-Fi là mở luôn ô mật khẩu |
| `VELA_DEVICE_ID` | sim, test | thay Device ID |
| `VELA_TAP=1` | sim | tự chạm nút lúc khởi động |
| `VELA_DEMO=mua,nhac,viec,hengio` | sim, bo | [chế độ demo](#chế-độ-demo) |
| `VELA_SHOT=f.raw` | sim | chụp màn hình rồi thoát |
| `VELA_SHOT_MS` | sim | chờ bao lâu mới chụp, mặc định 1500 |
| `VELA_TOUCH="800:360,400 1900:360,600>360,200 3000:90,300+1200"` | sim | ngón tay giả: ở mili giây 800 chạm điểm `360,400`; `>x,y` là kéo tới đó, `+ms` là giữ thêm trước khi nhả |

Chụp lại mọi ảnh trong tài liệu: `docs/giao-dien/chup-sim.sh`, xem [giao-dien.md](giao-dien.md).

Chụp một màn trên máy không có màn hình hoặc micro:

```bash
SDL_VIDEODRIVER=dummy SDL_AUDIODRIVER=dummy VELA_OPEN=settings VELA_SHOT=s.raw ./build-sim/vela-panel && tools/raw2png.py s.raw s.png
```

Thử cả phiên thoại mà không cần `vela-server`: chạy `python3 tests/mock_server.py 8000`, rồi mở sim với `VELA_SERVER=127.0.0.1:8000`. Server giả phát lại tiếng vừa nói. Chỉ lượt đầu tự kết thúc, từ lượt thứ hai phải chạm để ngắt lời.

Thử từ đánh thức với file ghi âm (WAV 16 kHz mono S16), in ra thời điểm nhận được và phần CPU đã dùng:

```bash
./build-test/test_wake_word ghi-am.wav
```

## Thử nhạc

`scripts/build-sim.sh` build luôn `music-player` (cần Rust). Mở sim rồi vào **Ứng dụng → Nhạc** là tới Khám phá; nút kính lúp để gõ tên bài không dấu. Mở thẳng:

```bash
VELA_OPEN=music ./build-sim/vela-panel
```

Không đặt `VELA_DEMO`: chế độ demo dùng bài giả. Cho bo thì build riêng bằng `scripts/build-music.sh`, `scripts/install.sh` tự chép kèm.

## Thử thiết lập ban đầu

Chạy sim khi chưa đặt địa chỉ server, hoặc ép mở:

```bash
VELA_OPEN=setup ./build-sim/vela-panel
```

Wi-Fi trên sim là giả, mật khẩu đúng là `12345678`. Để có server, chạy `python3 tests/mock_server.py 8000` rồi nhập `127.0.0.1`. Thêm `VELA_DEVICE_ID=wsclaim` để thấy màn mã rồi tự được nhận, `code` để ở lại màn mã, `denied` để bị từ chối.

## Chế độ demo

Xem các màn chưa có dữ liệu thật mà không cần server:

```bash
VELA_DEMO=mua,nhac,viec,hengio ./build-sim/vela-panel
```

Giá trị là các từ cách nhau bằng dấu phẩy: thời tiết `mua`, `may` hoặc `nang`; `nhac`; `viec`, `viec1`…`viec7` (bốn, hoặc một tới bảy lời nhắc sắp tới; `viec1` là câu dài); `hengio`, `hengio2`, `hengio3` (một tới ba hẹn giờ); `canlam42` (việc cần làm: bốn việc còn lại, hai việc đã xong; `canlam10` là một câu dài); `tin` (tin tức mẫu), `tinx01` (mở chủ đề 0, tin 1), `tinnghe` (đang đọc tin); `cau1`…`cau9` (diễn ngay câu đó); `reo`, `reodai` (đến giờ nhắc); `hetgio` (hết giờ hẹn sau 3 giây); `toigio` (đến giờ nhắc sau 3 giây); `baothuc` (báo thức sau 3 giây, chỉ có chuông); `loa`, `loamat`, `loakhong` ([loa Bluetooth](giao-dien.md#loa-bluetooth) đã nối, mất sau 3 giây, không tìm thấy); `loi1`…`loi7` (báo lỗi); `alexa` (làm như đang nghe "Alexa": ẩn nút micro khi không có nhạc). Bấm nút micro để diễn lần lượt, trên sim bấm phím 1–9 để chọn câu:

| Phím | Câu | Màn hình |
| --- | --- | --- |
| 1 | Mai trời có mưa không? | cảnh ngày mai |
| 2 | Hẹn giờ mười phút | màu dâng kín màn, thêm ô hẹn giờ |
| 3 | Tăng âm lượng lên | cột màu dâng tới mức mới |
| 4 | Mở bài khác đi | màn nhạc |
| 5 | Tắt nhạc | về màn chính, bỏ ô nhạc |
| 6 | Mở cài đặt | màn cài đặt |
| 7, 8 | Tắt, bật từ đánh thức | đổi thật và được lưu lại |
| 9 | Về màn chính | màn chính |

Phím chữ trên sim: `R` đến giờ nhắc, `D` lời nhắc dài, `T` hết giờ hẹn sau 3 giây, `L` lỗi kế tiếp.

Kịch bản nằm ở `src/ui/demo/demo.c`, nhạc mẫu ở `demo_music.c`. Không đặt `VELA_DEMO` thì không phần nào của nó chạy.

## Thêm một màn

1. Tạo `src/ui/<tính năng>/<ten>.c`, cuối file khai báo `const screen_t screen_<ten> = { .create = create, .destroy = destroy };`. Thêm `.ring` nếu muốn màu vòng riêng lúc [chuyển màn](giao-dien.md#chuyển-màn).
2. Thêm tên vào dòng `extern` trong `src/ui/shell/screens.h`.
3. Thêm một dòng vào bảng `SCREEN` của `device_panel.c` để mở được bằng `VELA_OPEN`. Muốn trợ lý mở được thì thêm cả vào bảng `SCREEN` của `tool_panel.c`.
4. Mở bằng `screen_open(&screen_<ten>)`. CMake gom file theo mẫu, nên chạy lại script build là đủ. Thêm thư mục con mới thì khai báo trong `UI_DIRS` của `CMakeLists.txt`.

Quy tắc:

- Màn tự vẽ cả phần đầu, nút góc dùng `header_btn`.
- `lv_timer` tự tạo thì xóa trong `destroy()`. Object do khung tự xóa.
- Chỉ luồng chính gọi `lv_*`. Việc chậm (mạng, đọc thiết bị) đặt ở luồng khác.
- Dùng `lbl`, `text_at`, `box` trong `widgets.h`; màn có nền cảnh và nút lớn thì dùng các hàm trong `stage.h`. Vẽ thẳng trong sự kiện vẽ thì dùng `paint.h` (hình, chữ, cắt chữ), đừng viết lại trong màn.
- Màu theo vai trò lấy từ `skin.h`: truyền màu riêng của màn ở Vịnh biển, hai cảnh kia tự ra màu chung. Chỉ hỏi `land_on()`, `city_on()` khi bố cục hoặc hình vẽ khác nhau.
- Chữ nhỏ nhất 20 px (`FONT_SMALL`). Chữ tràn thì rút gọn câu, không thu nhỏ font.
- Cỡ truyền cho `fonts_make()` là cỡ ở mức chữ Vừa. Xem lại màn ở mức Rất lớn (`echo 2 > ~/.vela_text_size`); chữ trong ô hẹp thì gọi `squeeze()`, nó thu dần nhưng không nhỏ hơn cỡ Vừa.
- Chữ hiện trên màn viết tiếng Việt trong `tr()`, bản tiếng Anh thêm vào `src/platform/lang_en.c`; chữ của trang web thì dùng `t()` và `assets/web/en.js`. Quên thì `tests/check_lang.py` báo. Bảng hằng để nguyên chữ Việt, gọi `tr()` lúc dùng.

`music.c` là ví dụ ngắn. Font icon đã cắt gọn: chỉ dùng được các tên có trong `src/platform/icons_table.c`.

## Chụp màn hình và giả lập chạm trên bo

Ứng dụng dùng DRM nên `/dev/fb0` không phải ảnh đang hiện. Gửi `SIGUSR1` để ứng dụng tự ghi ảnh:

```bash
adb shell 'kill -USR1 $(pidof vela-panel); sleep 1' && adb pull /tmp/screen.raw . && tools/raw2png.py screen.raw screen.png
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

## Phát hành bản cập nhật

Dùng cho panel đã cài bằng `scripts/install.sh` ít nhất một lần từ khi có tính năng này. Tăng `FIRMWARE_VERSION` trong `src/net/device.h` để dễ nhận ra bản; quên cũng vẫn cập nhật được, vì server so theo nội dung file.

```bash
scripts/build-board.sh && scripts/build-music.sh && scripts/package.sh
```

Mở **Thiết bị → Firmware** trên web quản trị, thả cả ba file trong `build-board/package/`, rồi chọn thiết bị để cài. Cách panel tải, chạy thử và quay về bản cũ: [kien-truc.md](kien-truc.md#cập-nhật).
