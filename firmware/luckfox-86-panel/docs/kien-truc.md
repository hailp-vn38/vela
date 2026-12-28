# Kiến trúc firmware

Một tiến trình C11 (bộ phát hiện từ đánh thức là C++17), liên kết tĩnh, cài ở `/usr/lib/vela/<mã bản build>/vela-panel`. Hệ điều hành xuất xưởng giữ nguyên.

## Các luồng

| Luồng | Mã | Việc |
| --- | --- | --- |
| Chính | `src/ui/main.c` | LVGL: vẽ, cảm ứng, bộ đếm giờ. **Luồng duy nhất được gọi `lv_*`** |
| Phiên | `src/voice/session.c` | mạng và trình tự hội thoại |
| Thu | `src/audio/mic.c` | đọc `arecord`, chờ từ đánh thức hoặc nén Opus |
| Phát | `src/audio/speaker.c` | giải nén Opus, ghi vào `aplay` |
| Nhạc (hai luồng) | `src/audio/player.c` | một luồng đọc sự kiện của `music-player`, một luồng đưa tiếng của nó ra `aplay` |
| Wi-Fi (hai luồng) | `src/platform/wifi.c`, phần chạm vào sóng sau `wifi_radio.h`: `wifi_board.c` và `wifi_events.c` cho bo, `wifi_sim.c` cho bản sim | một luồng quét, kết nối và đọc trạng thái mỗi 3 giây (giao diện hỏi bằng `wifi_link()`), một luồng ghi sự kiện của `wpa_supplicant` |
| Trang web | `src/net/web.c` | một luồng mở và đóng cổng; CivetWeb có luồng riêng để trả lời trình duyệt |
| Thời tiết | `src/net/weather.c` | lấy dự báo từ Open-Meteo mỗi 30 phút, tìm nơi theo tên |

## Thư mục

| Thư mục | Nội dung |
| --- | --- |
| `src/net/` | TCP, HTTP, WebSocket, thời tiết, tin tức, định danh và địa chỉ server |
| `src/audio/` | micro, loa, từ đánh thức, trình phát nhạc |
| `src/voice/` | phiên thoại, sau `voice.h` |
| `src/platform/` | màn hình, cảm ứng, Wi-Fi, lưu cấu hình, đèn nền |
| `src/panel/` | lời nhắc, việc cần làm, hẹn giờ, âm lịch, lời bản tin sáng, lưới ghim, kho ảnh. Không gọi LVGL. Chỉ dùng trên luồng chính, trừ kho ảnh `album.c` gọi được từ mọi luồng |
| `src/ui/shell/` | chuyển màn, màn chờ, cử chỉ, sóng báo lỗi |
| `src/ui/parts/` | mảnh giao diện dùng chung |
| `src/ui/home/`, `music/`, `news/`, `todo/`, `weather/`, `clock/`, `settings/` | các màn theo tính năng; `clock/` gồm hẹn giờ, lời nhắc, lịch, chuông và báo thức |
| `src/ui/talk/` | lớp thoại, trả lời bằng hình, tool của trợ lý |
| `src/ui/demo/` | [chế độ demo](phat-trien.md#chế-độ-demo) |

`net`, `audio`, `voice`, `panel` và một phần `platform` nằm trong thư viện `core`, build và test được mà không cần LVGL (`-DPLATFORM=test`). `device_tools.c` và các `tool_*.c` cũng không gọi LVGL nhưng dùng các hàm của giao diện, nên ở `ui/talk/` và test của nó tự thay các hàm đó.

## Giao diện và phần thoại

Hai bên gặp nhau ở `src/voice/voice.h`:

- Sau `voice.h` là phiên thật (`session.c`), hoặc phiên diễn sẵn của demo, chọn bằng `voice_use()` (`driver.h`). Các màn không cần biết đang dùng bên nào.
- Giao diện gọi `voice_tap()` khi người dùng chạm nút, `voice_set_wake()` khi bật/tắt từ đánh thức.
- Phần thoại ghi trạng thái vào `model.c` (có khóa) và tăng `voice_version()`.
- Lỗi có loại (`voice_fault()`) và số thứ tự; `fault.c` thấy số mới thì hiện sóng báo lỗi. Mất Wi-Fi do giao diện tự nhận ra khi không nối được server.
- Lớp thoại (`talk.c`, nổi trên mọi màn) so phiên bản mỗi 20 ms, khác thì đọc lại bằng `voice_get()` và `voice_lines()`.
- Tool của trợ lý (Device MCP): `mcp.c` giữ một chỗ cho lệnh đang chờ, `device_panel.c` lấy lệnh mỗi 20 ms và chạy trên luồng LVGL, trả kết quả bằng `voice_tool_done()`. Luồng phiên không đứng chờ. Danh sách tool: [tool-thiet-bi.md](tool-thiet-bi.md).

## Một phiên thoại

```
chạm hoặc "Alexa" ─► POST /voice/ota/ ─► WebSocket ─► hello ─► listen start (auto)
                                                     │
        ┌──────────── loa phát hết ◄─ tts stop ◄─────┤
        ▼                                            │
   LISTENING ── stt ──► THINKING ── tts start ──► SPEAKING
```

| Trạng thái | Micro | Chạm nút thì |
| --- | --- | --- |
| `VOICE_IDLE` | chờ từ đánh thức, không gửi đi; tắt nếu đã tắt trong Cài đặt | mở phiên |
| `VOICE_CONNECTING` | tắt; nếu được đánh thức thì thu và giữ lại | hủy |
| `VOICE_LISTENING` | gửi | kết thúc phiên |
| `VOICE_THINKING` | gửi | kết thúc phiên |
| `VOICE_SPEAKING` | tắt | ngắt lời: gửi `abort`, bỏ tiếng tới `tts stop`, rồi nghe tiếp |

- Địa chỉ WebSocket và token do phản hồi OTA cấp mỗi lần mở phiên. Thiết bị chưa được duyệt nhận mã sáu chữ số thay cho địa chỉ.
- Hai cách nhận mã, tùy cài đặt trên server: OTA trả thẳng mã, hoặc server mở phiên rồi gửi dòng `stt` "Mã kết nối: …". Gặp mã thì luồng phiên giữ trạng thái `LINK_CODE`, tự hỏi lại mỗi 3 giây tới khi thiết bị được nhận. Màn Server gọi `voice_check(true)` để thử địa chỉ vừa nhập.
- Trong lúc chờ mã, panel không nghe từ đánh thức.
- Không ai nói trong 60 giây (`QUIET_LIMIT_S`) thì phiên tự kết thúc. Phiên mở bằng từ đánh thức mà 15 giây chưa có câu nào (`WAKE_QUIET_S`) thì kết thúc, coi như nhận nhầm.
- `poll` chờ đồng thời socket và một pipe đánh thức. Nút chạm, gói micro mới và loa phát xong đều ghi vào pipe này.

Giao thức đầy đủ: [websocket-protocol-v1](../../../docs/reference/websocket-protocol-v1.md). Đăng ký thiết bị: [device-enrollment-and-admission](../../../docs/guides/device-enrollment-and-admission.md).

## Âm thanh

| | Thu | Phát |
| --- | --- | --- |
| Định dạng | 16 kHz mono, Opus 24 kbit/s | 24 kHz mono, Opus |
| Khung | 60 ms | 60 ms |
| Hàng đợi | 84 gói (khoảng 5 giây), đầy thì bỏ gói cũ nhất | 64 gói (khoảng 3,8 giây), đầy thì chặn luồng phiên |

- `pcm_board.c` chạy `arecord` và `aplay` làm tiến trình con, vì binary tĩnh không nạp được plugin ALSA của hệ thống. `pcm_sim.c` dùng SDL. Cả hai cùng cài đặt `pcm.h`.
- Ai được dùng loa: phiên thoại và chuông xin bằng `player_hold()`, nhạc im tới khi hết người giữ. Nhạc chờ `speaker_wait_free()` rồi mới mở loa. Micro chờ từ đánh thức chỉ mở khi `player_busy()` là sai và `speaker_idle()` là đúng.
- "Loa đã phát hết" nghĩa là đóng stdin của `aplay` rồi chờ nó thoát. Micro chỉ mở lại sau mốc này để không thu tiếng của chính panel.
- Loa chỉ mở sau khi `arecord` đã đóng (`mic_wait_closed()`), do phần cứng dùng chung xung nhịp. Xem [phan-cung.md](phan-cung.md#alsa).
- `aplay` hoặc `arecord` không phản hồi trong 2 giây (`STALL_MS`) thì bị coi là hỏng và bị dừng, để phiên thoại không kẹt theo.
- Gom 3 gói (180 ms) trước khi phát để chịu mạng rung.
- Pipe tới `aplay` thu nhỏ còn 4 KB. Pipe mặc định 64 KB làm trễ thêm khoảng 1,3 giây.

### Tiếng "ting" khi nối xong

`chime.c` kêu một lần mỗi phiên, lúc phiên vừa nối xong và bắt đầu nghe. Mẫu âm: [`giao-dien/tieng-ting.html`](giao-dien/tieng-ting.html), đã chọn "Ting" (0,42 giây).

- Không kêu nếu người dùng đang nói liền sau "Alexa" (`mic_spoken()`), hoặc nối thất bại. Độ to theo âm lượng loa, âm lượng 0 thì im.
- Phát ở 16 kHz qua một `aplay` riêng (`pcm_chime()`), nên không phải đóng micro. Loa 24 kHz mở ra thì cắt nó trước.
- Micro thu lại cả tiếng này. Thử với model Silero của server: xác suất là lời nói cao nhất 0,11, nên không bị coi là câu nói.
- **Chưa thử trên bo:** micro và loa cùng mở ở 16 kHz, và ngưỡng `SPEECH_LEVEL` trong `mic.c`. Nói liền sau "Alexa" mà vẫn kêu thì hạ ngưỡng; phòng ồn mà không bao giờ kêu thì tăng.

### Nhạc

`music-player` (Rust, `crates/music`) tìm bài trên YouTube Music, tải và giải mã. `player.c` chạy nó làm tiến trình con khi cần lần đầu, chết thì lần phát sau tự chạy lại.

- Giao thức, mỗi dòng một JSON: lệnh vào stdin, sự kiện ra stderr. Tiếng ra stdout, S16 mono 48 kHz. Danh sách lệnh và sự kiện ở đầu `crates/music/src/bin/music-player.rs`.
- Ngừng đọc stdout là nhạc ngừng, nên lúc nhường loa không cần báo cho `music-player`. Ống này chỉ chứa khoảng 40 ms, để tua hoặc đổi bài không còn sót tiếng cũ.
- Phát một bài thì `player.c` hỏi thêm các bài hợp với nó (`radio`) làm hàng đợi; gần hết lại hỏi tiếp.
- Phát cả một danh sách (`player_play_list()`) thì hàng đợi là danh sách đó, hết mới hỏi `radio`.
- Đứt mạng giữa bài thì mở lại một lần đúng chỗ đang nghe. YouTube trả 403 thì thử lại một lần sau 1,5 giây, vẫn vậy thì báo lỗi và không nhảy bài.
- Kho nhạc (`src/audio/music_catalog.c`): lệnh `explore` lấy gợi ý, bảng xếp hạng và nghệ sĩ; `open` lấy các bài của một danh sách, tối đa 50. `src/ui/music/library.c` đổi chúng thành các kệ cho giao diện.
- Ảnh do `music-player` tải, giải mã và ghi ra tệp điểm ảnh thô trong thư mục cache: `cover.raw` 292×292 cho đĩa, `art/*.raw` 320×320 cho kệ. Panel không giải mã JPEG.
- Lời bài hát (`src/audio/song_lyrics.c`): mỗi khi một bài bắt đầu, `player.c` gửi lệnh `lyrics`. Có mốc thời gian thì lấy từ LRCLIB (`lrclib.net`, nhận tên bài, ca sĩ và độ dài), không có thì lấy chữ thuần của YouTube Music, rồi tới chữ thuần của LRCLIB. `src/ui/music/lyrics.c` đưa cho màn lời, dùng:
  - `song_lyrics_get()`: các câu, `n` là 0 khi không có lời hoặc chưa tải xong (`loading`). Đổi bài là lời cũ mất ngay. Câu rỗng là đoạn dạo nhạc.
  - `player_ms()`: vị trí trong bài tới mili giây.
  - `player_seek_ms()`: tua tới đúng đầu một câu.
- `player_hold()`: phiên thoại và chuông báo giữ loa, nhạc im và loa đóng hẳn. Hết người giữ thì phát tiếp.
- **Đang phát nhạc thì micro tắt**, vì hai chiều phải cùng tần số và chưa có khử vọng. Nút micro tự hiện ra để chạm. Thiết kế để vẫn nghe được "Alexa": [am-thanh-song-cong.md](am-thanh-song-cong.md).
- Nhờ mở nhạc trong phiên thoại thì đọc xong câu trả lời là hết phiên, để nhạc có loa. Có nhạc đang chờ mà không ai nói trong 15 giây thì phiên cũng kết thúc.
- Các màn lấy bài đang phát và gửi lệnh qua `src/ui/music/music_data.h`, lấy các kệ qua `library.h`. Sau `music_data.h` là trình phát thật hoặc nhạc mẫu của demo (`music_use()`).
- Dùng thẳng `player.h`: `music_search.c`, `tool_music.c` (tìm bài), `alarm.c` (nhạc báo thức có chạy không), `alert.c` (giữ loa cho chuông).

### Báo thức và bản tin buổi sáng

- `src/ui/clock/alarm.c` lo nhạc, đèn nền và cảnh bình minh; `alert.c` giữ hàng đợi chuông và gọi nó. Nhạc to dần nhờ `speaker_rise()`, không đổi âm lượng đã lưu.
- `src/panel/briefing.c` soạn lời, không gọi LVGL. `briefing_screen.c` hiện màn và gọi `voice_speak()`. Đang có phiên thì `voice_speak()` từ chối, nên màn đợi hết phiên rồi mới đọc.
- `voice_speak()` mở phiên rồi gửi `direct_speech`: server đọc nguyên văn, không qua LLM. Panel khai báo `features.direct_tts`, nên lệnh `/speak` của trang quản trị cũng dùng được khi panel đang có phiên.
- Giờ dạng `18:00` được đổi thành "18 giờ" trước khi gửi. Lời dài nhất vẫn dưới giới hạn 1024 ký tự của server.

### Tin tức

- `src/net/news.c`: một luồng nền hỏi `/voice/news` mỗi 10 phút, hỏng thì thử lại sau 30 giây, và tải ảnh cho tối đa ba tin giao diện sắp hiện. Server đã cắt và giải mã ảnh, panel chỉ việc vẽ ([ADR 0176](../../../docs/adr/0176-news-for-devices.md)).
- `src/ui/news/news_screen.c` là chồng báo, `news_page.c` là một tin, `news_parts.c` giữ bản chép tin, màu và phần vẽ chung. Đang mở một tin thì bản chép đứng yên, để tin không đổi dưới tay người đọc.
- `voice_read()` đọc nhiều đoạn trong một phiên, mỗi đoạn một `direct_speech` cách nhau ít nhất 1,1 giây vì server chỉ nhận một lời mỗi giây. Đọc xong thì đóng phiên, không nghe tiếp. Màn tin theo `voice_reading()` để lật trang.

### Trang web của panel

Người trong nhà mở `http://<IP của panel>` để xem trạng thái và chỉnh âm lượng, độ sáng, màn chờ, từ đánh thức, tiếng ting, im lặng ban đêm, không qua server.

- `src/net/web.c`: cổng, mã PIN, đăng nhập, `/api/login`, `/api/status` và `/api/settings`. HTTP do CivetWeb lo. Trên bo dùng cổng 80, bận thì 8080; không mở được thì 30 giây sau thử lại.
- `src/ui/settings/web_panel.c`: mỗi giây gom số liệu trên luồng LVGL thành JSON rồi đưa cho `web_publish()`. Luồng web chỉ đọc bản này, không gọi vào giao diện.
- Đổi mức từ web: `/api/settings` kiểm tra tên và khoảng giá trị, sai một mục thì từ chối cả lệnh. Mọi cài đặt này nằm trong một bảng ở `src/net/web_settings.h`. Luồng LVGL lấy lệnh bằng `web_take()` mỗi 50 ms, áp dụng rồi đưa số liệu mới; trình duyệt chờ bản đó tối đa 3 giây, quá hạn thì lệnh bị bỏ.
- Lệnh từ web: `POST /api/action` với `{"action": …}` đi cùng đường với `/api/settings`, luồng LVGL lấy bằng `web_take_action()`. Lời nhắc, hẹn giờ và việc cần làm ở `src/panel/web_action.c` (danh sách lệnh trong `web_action.h`), nhạc ở `web_panel.c` vì phải qua `music_data.h`. Luật chung với giọng nói (tính giờ nhắc, giới hạn năm 2037, không lưu được thì hoàn lại) nằm trong `reminder.c` và `todo.c`. Không làm được thì trả 409 kèm mã lỗi, trang web đổi mã thành câu.
- `src/net/web_place.c`: `POST /api/places` tìm nơi theo tên (chờ Open-Meteo tối đa 22 giây, mỗi lúc một lần tìm), `PUT /api/place` chọn nơi. Không qua luồng LVGL vì `weather.h` gọi được từ mọi luồng.
- `src/net/web_music.c`: `POST /api/songs` tìm bài, chờ `music-player` tối đa 20 giây. Trang web có chỗ chứa kết quả riêng (`FIND_WEB` trong `player.h`), nên không đụng tới danh sách đang hiện trên panel hay danh sách trợ lý vừa đọc. Lệnh `music_open` chỉ nhận id có trong kết quả tìm gần nhất của web.
- `assets/web/`: ba tệp HTML, CSS, JS nhúng vào firmware, không cần bước build. Trang dùng chung font Montserrat và font biểu tượng với màn hình: `web_panel.c` đưa hai font có sẵn trong firmware cho `web_add_file()`, nên không tốn thêm bộ nhớ.
- `src/ui/settings/web_screen.c`: màn có mã QR, mã PIN và nút bật tắt.

### Album ảnh

Ảnh đi thẳng từ trình duyệt vào bo, không qua server.

- `assets/web/app.js` đọc ảnh, xoay theo EXIF, cắt vuông, thu về 720×720 rồi gửi điểm ảnh thô (lam, lục, đỏ; 1.555.200 byte) kèm một JPEG 360×360 cho lưới ảnh trên web. Nhờ vậy panel không cần bộ giải mã ảnh, và ảnh gốc không được gửi đi.
- `src/net/web_album.c`: `GET` và `POST /api/photos`, `GET /api/photos/<số>/thumb`, `DELETE /api/photos/<số>`, `PUT` và `DELETE /api/photos/<số>/chosen`. Tất cả đều cần đăng nhập. Ảnh được ghi dần xuống đĩa, không giữ cả ảnh trong RAM.
- `src/panel/album.c`: mỗi ảnh là hai tệp trong `/opt/album`. Ghi ra tệp `.tmp`, `fsync` rồi mới đổi tên; lần chạy sau dọn tệp dở. Thôi nhận ảnh khi đủ 1.000 ảnh (khoảng 1,5 GB) hoặc khi phân vùng còn dưới 500 MB.
- `src/ui/album/album_screen.c`: màn xem. Một luồng nền đọc sẵn ảnh đang xem và hai ảnh bên cạnh, tốn khoảng 10 MB RAM lúc mở màn; rời màn thì trả lại.
- `src/ui/shell/photo_frame.c`: khung ảnh của màn chờ, gọi từ `screensaver.c`. Giữ hai ảnh, khoảng 4 MB RAM, thoát màn chờ thì trả lại. Màn chờ và màn Album dùng chung `album_want()`, nên màn Album thôi hỏi ảnh khi bị màn chờ che và hỏi lại khi màn chờ tắt.
- Ảnh nằm ở `/opt` vì `/data` chỉ có 256 MB. Ghi lại toàn bộ `rootfs` thì mất album.
- `assets/web/`: HTML, CSS và JS, nhúng vào binary lúc build.
- Đăng nhập: đúng mã thì nhận cookie 90 ngày. Sai 5 lần thì khóa 1 phút, các lần sau gấp đôi, tối đa 64 phút. Đổi mã thì mọi trình duyệt phải nhập lại.
- Chỉ nhận `Host` là địa chỉ IP hoặc `localhost`, để tên miền lạ trỏ vào panel không đọc được gì. Vì vậy mở bằng tên máy do router đặt sẽ bị từ chối. Yêu cầu POST phải có `Origin` khớp với `Host`.
- HTTP không mã hóa: chỉ dùng trong mạng nhà, không mở ra Internet.

### Ảnh phong cảnh

`src/panel/scenery.c` giữ 12 ảnh trong `/opt/scenery` (18 MB), chỉ gọi ra mạng khi người dùng chọn "Phong cảnh" cho màn chờ.

- Nguồn là `https://picsum.photos` (ảnh Unsplash, dùng miễn phí, không cần tài khoản). Danh sách 81 ảnh trong `PICTURE[]` đã chọn tay để không có chân dung hay nhãn hiệu. Dịch vụ thấy địa chỉ IP của nhà; panel không gửi gì khác.
- Lần đầu tải đủ 12 ảnh, mỗi ảnh khoảng 100 KB. Sau đó cứ hai tiếng (`SCENERY_EVERY_S`, tính từ lần tải trước hoặc từ lúc khởi động) một ảnh mới thay ảnh cũ nhất, đi hết danh sách mới lặp lại.
- Panel không có TLS và bộ giải mã JPEG nên mỗi ảnh là một lần chạy `music-player --picture <url> <tệp>`, xong là thoát. Hỏng thì thử lại sau 30 giây, rồi gấp đôi, tối đa 8 phút; trong lúc đó vẫn chạy bộ đang có.
- Tệp cùng định dạng với album. Số của ảnh phong cảnh là số âm, nên `album_read()` và `album_want()` đọc được cả hai loại.

### Không làm phiền

`src/platform/quiet.c` giữ trạng thái, gọi được từ mọi luồng. `alert.c` hỏi `quiet_on()` lúc lời nhắc tới giờ, `chime.c` hỏi trước khi kêu "ting". Không hạ âm lượng, vì `chime_ring()` luôn kêu ít nhất mức 30 %.

### Từ đánh thức

`src/audio/wake_word.cc` chạy model "Alexa" của microWakeWord (`models/alexa.tflite`, nhúng vào binary) bằng TFLite Micro ngay trên bo. Tiếng thu lúc rảnh không rời thiết bị.

- Micro có ba chế độ: `MIC_OFF`, `MIC_WAKE`, `MIC_SEND`. Nghe thấy "Alexa" thì luồng thu tự chuyển sang `MIC_SEND` mà không đóng `arecord`, nên nói liền "Alexa, bật đèn" không mất đầu câu.
- Tiếng giữ lại lúc kết nối được gửi tối đa 4 gói mỗi lượt (`SEND_BURST`). Hàng đợi VAD của server mặc định chứa 32 lệnh, tràn thì server đóng phiên.
- Không gửi `listen detect`: server coi `text` của nó là câu người dùng đã nói.
- Sau mỗi lần bắt đầu chờ có khoảng 1 giây chưa phát hiện, để model quên tiếng cũ.
- Micro hỏng lúc rảnh thì 30 giây sau thử lại.
- Đổi từ khóa: thay file model, `CUTOFF`, `WINDOW` trong `wake_word.cc` theo file `.json` đi kèm, và `WAKE_WORD` trong `wake_word.h`. Model dùng phép toán khác thì thêm vào `ops` và `KERNELS` trong `CMakeLists.txt`.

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
| `/data/wake_word` | nghe từ đánh thức: 1 bật, 0 tắt | 1 |
| `/data/chime` | tiếng ting khi nối phiên: 1 bật, 0 tắt | 1 |
| `/data/quiet_until` | không làm phiền bật bằng tay: số dương là im tới mốc đó (giây Unix), số âm là không im tới mốc đó | 0 |
| `/data/quiet_nightly` | không làm phiền mỗi đêm: 1 bật, 0 tắt | 0 |
| `/data/quiet_from`, `/data/quiet_to` | giờ bắt đầu và kết thúc im lặng, phút trong ngày; giờ kết thúc cũng là lúc tự tắt khi bật bằng tay | 1320, 360 |
| `/data/idle_seconds` | số giây chờ trước màn chờ, 15–600; 0 là không nghỉ | 60 |
| `/data/gesture_up`, `_down`, `_left`, `_right` | ứng dụng mở khi vuốt 2 ngón: số thứ tự trong bảng `APP` của `apps.c`, -1 là không | -1 |
| `/data/pin_cells` | các mục ở màn ghim, dạng `mục:ô` (bảng `PIN` của `pin_grid.c`), `-` là đã bỏ hết | `0:0 1:1 2:2 3:10 5:14` |
| `/data/saver_photos` | ảnh ở màn chờ: 0 không, 1 album, 2 phong cảnh tải từ mạng | 1 |
| `/data/saver_every` | mỗi ảnh ở màn chờ đứng mấy giây, 10–86400 | 30 |
| `/data/slogan` | câu hiện ở màn chờ, tối đa 60 ký tự; không có tệp là không hiện | – |
| `/data/text_size` | cỡ chữ của cả panel: 0 vừa, 1 lớn, 2 rất lớn, 3 nhỏ | 0 |
| `/data/theme` | cảnh nền ba màn chính: 0 vịnh biển, 1 ruộng bậc thang, 2 thành phố | 0 |
| `/data/saver_day`, `/data/saver_night` | đèn nền lúc nghỉ, ngày và đêm, phần trăm | 30, 10 |
| `/data/place` | nơi xem thời tiết | – |
| `/data/news_seen` | tin mới nhất đã xem | 0 |
| `/data/language` | ngôn ngữ giao diện: 0 tiếng Việt, 1 tiếng Anh | 0 |
| `/data/web_on` | trang web của panel: 1 bật, 0 tắt | 1 |
| `/data/web_pin`, `/data/web_token` | mã PIN và khóa đăng nhập của trang web, **bí mật**, tự tạo | – |
| `/data/reminders` | lời nhắc, một dòng JSON | – |
| `/data/todos` | việc cần làm và việc đã xong hôm nay, một dòng JSON | – |
| `/data/music/` | phiên ẩn danh của YouTube Music và ảnh bìa, tự tạo | – |
| `/opt/album/` | ảnh của album: `<số>.bgr` là điểm ảnh, `<số>.jpg` là ảnh nhỏ cho trang web, có `<số>.sel` là ảnh được chọn cho màn chờ | – |
| `/data/wpa_supplicant.conf` | mạng Wi-Fi đã lưu, **có mật khẩu** | – |

Khóa mới phải khai báo trong bảng `SETTING` của `storage.c`, không thì không lưu được. Nhờ vậy "Xóa mọi cài đặt" (`store_erase()`) không bỏ sót khóa nào; nó chỉ giữ lại `voice_client_id`.

Muốn cài đặt mới đổi được từ trang web: thêm một dòng vào `WEB_SETTINGS` trong `src/net/web_settings.h`, viết `get_<tên>()` và `set_<tên>()` trong `web_panel.c` (thiếu thì không biên dịch được), rồi thêm ô nhập có `name="<tên>"` vào biểu mẫu trong `assets/web/index.html`.

Đo khoảng thời gian thì dùng `mono_ms()` hoặc `mono_s()` trong `src/platform/mono.h`, vì giờ thường có thể nhảy khi được chỉnh qua mạng.

Bản sim ghi vào `~/.vela_<tên>`. Ghi cấu hình qua `store_set_*`: ghi file tạm, `fsync` rồi đổi tên, vì panel có thể bị cắt điện bất kỳ lúc nào.

Device ID gửi lên server là MAC của `wlan0`. Không đọc được MAC thì dùng UUID ở trên.

## Khởi động

`scripts/S99lvgl` thay bản cùng tên trong `/etc/init.d/`:

- Chạy bản ghi trong `/usr/lib/vela/current`, không có thì chạy `/usr/bin/t_s` của cách cài cũ, rồi `86UI_demo` của nhà sản xuất.
- Log của ứng dụng (`log_line()`, ra stderr) nối vào `/tmp/t_s.log`, tối đa 256 KB.
- Ứng dụng thoát thì ghi một dòng vào `/tmp/t_s.crash` rồi chạy lại sau 1 giây. Chết trong vòng 30 giây ba lần liên tiếp thì chờ 10 giây, từ sáu lần thì chờ 60 giây.
- Bản init trước lần cài đầu được giữ ở `/etc/S99lvgl.v1.bak`.

## Cập nhật

`src/net/update.c` hỏi server mỗi 15 phút, tải bản mới và kiểm tra SHA-256. `src/ui/shell/updater.c` cài lúc panel rảnh. Thiết kế chung với server: [firmware-update-design.md](../../../docs/firmware-update-design.md).

| `/usr/lib/vela/` | Nội dung |
| --- | --- |
| `<mã bản build>/` | `vela-panel` và `music-player` của một bản |
| `current` | bản đang dùng |
| `previous` | bản trước, để quay về |
| `staged` | bản đã tải xong, chờ cài |
| `trial` | có khi `current` đang chạy thử; số lần đã khởi động |

- Các file chữ được thay bằng ghi file tạm, `fsync` rồi đổi tên. `current` đổi sau cùng, nên mất điện lúc nào cũng còn một bản chạy được.
- Bản mới sống được 60 giây và hỏi được server thì xóa `trial`. Quá 10 phút chưa hỏi được thì ứng dụng thoát mã 75.
- `S99lvgl` quay về `previous` khi gặp mã 75 hoặc khi chạy thử quá ba lần. `S99lvgl` không nằm trong gói cập nhật, muốn đổi nó phải chạy `scripts/install.sh`.
