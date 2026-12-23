# Phần cứng Luckfox Pico 86 Panel 1408

Mỗi mục ghi nguồn theo ký hiệu:

- **[S]** sơ đồ nguyên lý, device tree hoặc mã kernel của Luckfox.
- **[W]** wiki Luckfox.
- **[Đ]** tác giả [luckfox-86-panel-ui](https://github.com/vienkmt/luckfox-86-panel-ui) đo trên bo thật.
- **[?]** suy luận, chưa kiểm.

Dự án này chưa tự đo gì trên bo thật. Khi đo được, hãy sửa lại ký hiệu của mục đó.

## Tổng quan

| Hạng mục | Giá trị | Nguồn |
| --- | --- | --- |
| SoC | RV1106G3, 1 nhân Cortex-A7 (ARMv7, NEON, VFPv4). Wiki ghi 1,2 GHz, đo được khoảng 1,1 GHz, không có cpufreq | W, Đ |
| NPU | 1 TOPS, INT4/INT8/INT16. Firmware chưa dùng | W |
| RAM | 256 MB DDR3L. Hệ thống thấy khoảng 236 MB, trống khoảng 200 MB, không có swap | W, Đ |
| Lưu trữ | eMMC 8 GB | W |
| Màn hình | 720x720, RGB song song 18 bit, 48,87 Hz | S, Đ |
| Cảm ứng | GT911, I2C-3, địa chỉ 0x14 | S |
| Âm thanh | codec trong SoC, 1 micro hàn sẵn, 1 cổng loa | S |
| Mạng | Ethernet 10/100; Wi-Fi 6 chỉ băng 2,4 GHz và Bluetooth 5.2 (AIC8800DC) | W, S |
| Ngoại vi | 2 relay, RS485 cách ly, RTC có khay pin | W, S |
| Hệ điều hành | Buildroot 2023.02, kernel 5.10.160, uClibc 1.0.31, BusyBox 1.36 | Đ |

Các biến thể cùng dòng [W]: 0408 giống 1408 nhưng không có Wi-Fi. 0208 và 1208 dùng RV1106G2, RAM 128 MB. Firmware này chỉ nhắm tới 1408.

## Bảng chân

Số GPIO trong Linux = bank × 32 + nhóm (A=0, B=8, C=16, D=24) + số chân.

| Chức năng | Chân | Trong Linux | Nguồn |
| --- | --- | --- | --- |
| Relay 1 | GPIO1_A0 | GPIO 32, mức cao là đóng | S, W |
| Relay 2 | GPIO1_A1 | GPIO 33, mức cao là đóng | S |
| RS485 RX / TX | GPIO1_B0 / GPIO1_B1 | UART4, `/dev/ttyS4` | S, W |
| Console RX / TX | GPIO1_B3 / GPIO1_B2 | UART2, `ttyFIQ0`, 115200 8N1 | S |
| Đèn nền | GPIO3_D3 | PWM1, `/sys/class/backlight/backlight/brightness` | S |
| Cảm ứng SCL / SDA | GPIO3_D1 / GPIO3_D2 | I2C-3 | S |
| Cảm ứng ngắt / reset | GPIO0_A0 / GPIO3_D0 | GPIO 0 / GPIO 120 | S |
| Reset màn hình | GPIO0_A1 | GPIO 1 | S |
| LED hệ thống | GPIO3_C6 | `/sys/class/leds/work`, mặc định nháy theo tải CPU | S |
| Nút RECOVERY | GPIO4_C0 | – | S |
| Bluetooth | UART1 | `/dev/ttyS1` | S, Đ |

Nút RECOVERY và RESET nằm trên bo mạch, phải mở vỏ mới bấm được [?].

### Đầu nối

| Đầu nối | Chân | Nguồn |
| --- | --- | --- |
| Debug J1 (SH1.0, 3 chân) | 1 = RX của bo, 2 = GND, 3 = TX của bo | S |
| Loa J2 (MX1.25, 2 chân) | 1 = loa −, 2 = loa + | S |
| Pin RTC H2 | CR1220, 1 = +, 2 = GND | S |
| Relay P3 (bo đế) | 1 = L1, 2 = L0, 3 = L2, 4 = L3. Relay 1 đóng L0–L1, relay 2 đóng L2–L3 | S |
| RS485 và nguồn P5 (bo đế) | 1 = A, 2 = B, 3 = GND, 4 = VCC | S |

## Nguồn điện

- Wiki ghi 6–30 V DC. Sơ đồ bo đế ghi 12–24 V và dùng diode bảo vệ SMAJ26CA, loại bắt đầu dẫn ở trên 26 V. Nên cấp **12–24 V** [W, S].
- Cổng Type-C cũng nuôi được bo mạch chính, nhưng **không nuôi relay và RS485**: hai khối này lấy điện từ nhánh `VCC5V0_DC` sau mạch hạ áp, có diode chặn chiều ngược [S, W]. Cắm mỗi USB thì relay không đóng, đó không phải lỗi phần mềm.
- Khi có cáp Type-C, mạch chuyển FSUSB42 nối đường USB của SoC sang Type-C. Không có cáp thì nối sang hàng chân của bo đế [S].

## Màn hình

- Đồng hồ điểm ảnh 30 MHz, khung quét 812 x 756, ra 48,87 Hz, tức **20,5 ms mỗi khung** [S, Đ].
- Đường tín hiệu chỉ có 18 bit màu (RGB666) dù bộ đệm khung là 32 bit. Dải chuyển màu nhẹ có thể thấy sọc [S].
- DRM ở `/dev/dri/card0`, chỉ một lớp hiển thị (plane 55), hỗ trợ page flip. fbdev ở `/dev/fb0`: 32 bpp, thứ tự B, G, R, A, mỗi hàng 2880 byte [Đ].
- Không có GPU 3D, mọi điểm ảnh do CPU vẽ. Có khối RGA (`/dev/rga`) để chép và co giãn ảnh 2D, firmware chưa dùng [Đ].
- Vẽ lại toàn màn mất 15–20 ms, giới hạn nằm ở băng thông bộ nhớ [Đ].
- Đèn nền nhận 0–255 [S].

## Cảm ứng

- `/dev/input/event0`, tọa độ khớp sẵn với điểm ảnh, không cần hiệu chỉnh [Đ].
- Driver nạp dạng module: `/etc/init.d/S25goodix` gọi `insmod_goodix.sh`, script này kéo GPIO 0 và 120 để GT911 nhận địa chỉ 0x14, mất khoảng 1 giây [S]. Nếu ứng dụng khởi động trước lúc đó thì chưa có `event0`.

## Âm thanh

### Đường tín hiệu

- **Loa:** `LINEOUT` của codec → ampli LM4890 → cổng J2. Chân tắt của ampli được kéo cứng lên 3,3 V, nên **không có GPIO tắt tiếng**: ampli luôn chạy, có thể nghe tiếng xì nhỏ khi im lặng [S; phần tiếng xì là ?].
- **Micro:** một micro MEMS vào `MIC0`, tức kênh trái, nuôi bằng `MICBIAS` của codec. `MIC1` không nối [S].
- Wiki gọi cổng MX1.25 là cổng mở rộng micro. Sơ đồ cho thấy đó là đầu ra loa. **Không cắm micro vào J2.**
- Mạch không đưa tín hiệu loa ngược về kênh thu thứ hai, nhưng I2S của SoC có loopback số (`I2STDM Digital Loopback Mode`) làm được việc này [S]. Chưa thử trên bo, xem [am-thanh-song-cong.md](am-thanh-song-cong.md).

### ALSA

- Card 0 tên `rv1106-acodec`. Codec nhận 8–192 kHz, S16/S20/S24/S32 [S].
- **Thu và phát dùng chung xung nhịp.** Device tree đặt `rockchip,clk-trcm = <1>`, driver I2S vì thế bật `symmetric_rates`: khi một chiều đang mở, chiều kia phải cùng tần số lấy mẫu [S]. Firmware thu 16 kHz và phát 24 kHz nên **không được mở `arecord` và `aplay` cùng lúc**. `speaker.c` gọi `mic_wait_closed()` trước khi mở loa để giữ điều này. Muốn làm song công thì phải đưa cả hai về một tần số rồi tự đổi mẫu.
- Phía I2S của SoC yêu cầu tối thiểu 2 kênh [S]. `arecord -c 1` chạy được là nhờ lớp `plug` của thiết bị `default` tự đổi kênh [?]. Dùng thẳng `hw:0,0` thì phải mở 2 kênh.
- Bộ đệm ALSA cấp sẵn lúc boot chỉ 16 KB (`snd_soc_core.prealloc_buffer_size_kbytes=16`) [S]. Nếu `arecord` báo không đặt được `--buffer-time` thì giảm số này.

### Bộ trộn (`amixer`)

SDK đặt các giá trị sau lúc boot trong `/etc/init.d/S60micinit` [S]. Script viết tên rút gọn, bỏ hậu tố `Volume` của control trong driver:

| Mục | Giá trị | Ý nghĩa |
| --- | --- | --- |
| `ADC Mode` | `SingadcL` | thu đơn, kênh trái, đúng với cách nối micro |
| `ADC MIC Left Gain` | 3 | khuếch đại micro |
| `ADC ALC Left` | 26 | khuếch đại sau micro |
| `ADC MICBIAS Voltage` | `VREFx0_975` | điện áp nuôi micro |

Các mục khác hay cần: `ADC Digital Left Volume` (tăng giảm số), `ALC AGC Left Switch` (tự chỉnh độ lớn), `DAC LINEOUT Volume` (mức ra ampli) [S].

Kiểm tra theo thứ tự:

```bash
adb shell 'cat /etc/init.d/S60micinit; amixer | grep -A4 ADC'
```

```bash
adb shell '/etc/init.d/S99lvgl stop; arecord -f S16_LE -r 16000 -c 1 -d 3 /tmp/m.wav && aplay /tmp/m.wav; /etc/init.d/S99lvgl start'
```

## Lưu trữ

Bảng phân vùng trong SDK: `env` 32 KB, `idblock` 512 KB, `uboot` 256 KB, `boot` 32 MB, `oem` 512 MB, `userdata` 256 MB, `rootfs` 6 GB (`/dev/mmcblk0p7`) [S].

- `/data` nằm trên `userdata` [Đ]: cấu hình của ứng dụng ở đây, còn nguyên khi cài lại ứng dụng.
- `/oem/usr/ko` chứa module kernel, gồm cảm ứng và Wi-Fi [S].
- `/tmp` là RAM, mất khi khởi động lại [?].

## Mạng và cách vào bo

| Cách | Thông tin | Nguồn |
| --- | --- | --- |
| ADB qua USB | cắm Type-C, chạy `adb shell` | W, Đ |
| USB mạng (RNDIS) | bo ở `172.32.0.93`, đặt máy tính `172.32.0.100/24` | W |
| SSH | `root`, mật khẩu mặc định `luckfox` | W |
| Console | đầu nối J1, 115200 8N1, phải mở vỏ | W, S |

- `/proc/net/wireless` không có dòng `wlan0`. Đọc mức sóng bằng `iw dev wlan0 link` [Đ].
- Địa chỉ MAC của `eth0` được ghi vào `/data/ethaddr.txt` để giữ cố định [S].
- Múi giờ ở `/etc/TZ`, RTC chạy giờ UTC [Đ].
- Console có FIQ debugger: gõ `fiq` để vào, rồi `ps`, `bt`, `kmsg` hoặc `reset`. Vẫn dùng được khi hệ thống đã treo [Đ].
- **Phân giải tên miền chưa chắc chắn.** Repo tham khảo ghi binary tĩnh glibc không phân giải được tên miền trên bo. Bản build của dự án phân giải được trong container uClibc ARM, chưa thử trên bo. Nên nhập IP của server. Màn thời tiết phải tra tên miền của Open-Meteo, nên phụ thuộc việc này.

## Relay và RS485

Firmware chưa dùng hai khối này. Ghi lại để làm tiếp:

- Relay thử từ shell, bo phải được cấp nguồn DC. Tiếp điểm có thể đang nối tải thật, kiểm tra trước khi thử:

  ```bash
  adb shell 'cd /sys/class/gpio; [ -d gpio32 ] || echo 32 > export; echo out > gpio32/direction; echo 1 > gpio32/value; sleep 1; echo 0 > gpio32/value'
  ```

- RS485 tự đổi chiều thu phát bằng mạch, phần mềm chỉ đọc ghi `/dev/ttyS4`, không cần chân DE. Đã cách ly và có sẵn điện trở cuối đường 120 Ω, nên lưu ý khi đấu bo ở giữa bus [S].

## Cảnh báo

- **Không bật USB Mass Storage** (`UMS_EN=on` trong `S50usbdevice`). Rút cáp hoặc `reboot` khi máy tính đang giữ ổ làm kernel treo cứng [Đ].
- ADB mở qua mạng ở cổng 5555, không xác thực, và hệ thống không có `iptables` [Đ]. Cùng với mật khẩu root mặc định, ai trong mạng cũng vào được bo. Chỉ đặt bo trong mạng tin cậy và đổi mật khẩu bằng `passwd`.
- Load average khoảng 9 khi rảnh là bình thường: các luồng kernel của module camera `rockit` nằm ở trạng thái D, không tốn CPU [Đ].

## Tài liệu gốc

- [Trang sản phẩm](https://wiki.luckfox.com/Luckfox-Pico-86-Panel), [đăng nhập](https://wiki.luckfox.com/Luckfox-Pico-86-Panel/Login), [device tree](https://wiki.luckfox.com/Luckfox-Pico-RV1106/Luckfox-Pico-86-Panel/Device-Tree)
- Sơ đồ nguyên lý: [bo chính](https://github.com/LuckfoxTECH/Luckfox-Pico-docs/blob/HEAD/Hardware/Schematic/Luckfox-Pico-86-Panel.pdf), [bo đế](https://github.com/LuckfoxTECH/Luckfox-Pico-docs/blob/HEAD/Hardware/Schematic/86-Panel-Bottom-Board.pdf)
- [SDK](https://github.com/LuckfoxTECH/luckfox-pico): device tree `rv1106g-luckfox-pico-86panel.dts` và `rv1106-luckfox-pico-86panel-ipc.dtsi` trong `sysdrv/source/kernel/arch/arm/boot/dts/`, script khởi động trong `project/cfg/BoardConfig_IPC/overlay/`
- [Phần cứng, bản đo của luckfox-86-panel-ui](https://github.com/vienkmt/luckfox-86-panel-ui/blob/main/docs/01-phan-cung.md)
