# Tool để trợ lý điều khiển panel

Trạng thái ngày 28/12/2026: **đủ 24 tool đã có mã**. Đã qua `tests/run.sh`, biên dịch được cho bo, và chạy trên bản sim với server giả. **Chưa thử** với `vela-server` thật, với LLM và trên bo (mục 7).

## 1. Kết luận

- Dùng **Device MCP** đã có sẵn ở `vela-server`. Không phải sửa server.
- Có **24 tool**: trạng thái, âm lượng, độ sáng, mở màn, nghỉ màn, hẹn giờ (3), lời nhắc (4), việc cần làm (4), tắt chuông, từ đánh thức, thời tiết, tra lịch âm.
- Relay để sau vì cần quyết định về an toàn.
- Hết giờ thì kêu 7 hồi chuông, mỗi 1,5 giây một hồi, không nhỏ hơn mức âm lượng 30 %. Đang thoại thì đợi thoại xong mới kêu.

## 2. Panel đang có gì

| Chức năng | Hàm có sẵn | Làm tool? |
| --- | --- | --- |
| Âm lượng | `speaker_volume`, `speaker_set_volume` | Có |
| Độ sáng | `backlight_get`, `backlight_set` (thấp nhất 5 %) | Có |
| Mở màn | `home_show`, `screen_open`, `weather_open` | Có |
| Nghỉ màn | `screensaver_show` | Có, phải hoãn tới khi hết phiên (mục 5) |
| Hẹn giờ, tối đa 3 cái, tối đa 3 giờ | `countdown_start`, `_set`, `_hold` | Có |
| Chuông đang reo | `alert_active`, `alert_close` | Có |
| Từ đánh thức | `voice_set_wake` | Có |
| Thời tiết 8 ngày | `forecast_get`, `weather_summary` | Có |
| Trả lời bằng hình | `answer_level`, `answer_forecast` | Gọi kèm tool, không là tool riêng |
| Lịch âm, ngày lễ | `lunar.h` | Có |
| Đổi nơi xem thời tiết | `weather_search`, `weather_set_place` | Để sau: tìm qua mạng, hay ra nhiều nơi trùng tên |
| Nhạc | `player.h` | `self.music.search` (tìm, trả về và hiện tối đa 5 bài có đánh số), `self.music.play` (theo tên hoặc theo số vừa tìm), `self.music.control`. Hai tool đầu đợi kết quả tối đa 8 giây rồi trả lời tên bài thật; nhạc phát khi hết phiên |
| Relay 1, 2 | phần cứng có, firmware chưa dùng | Để sau (mục 8) |
| RS485 | phần cứng có | Không: chưa biết nối với thiết bị nào |
| Lời nhắc, tối đa 16 cái, lặp lại theo thứ | `reminder_add`, `_put`, `_skip`, `_remove` | Có, không dùng `server_create_reminder`… của server |
| Việc cần làm, tối đa 32 việc, không có giờ | `todo.h` | Có, `self.todo.*` |
| Tin tức | panel lấy từ server để hiện và đọc | Không: thuộc về server |
| Kết thúc hội thoại | server có `handle_exit_intent` | Không làm lại |

**Không bao giờ đưa cho trợ lý:** đổi hoặc quên Wi-Fi, đổi địa chỉ server, khởi động lại, cài firmware, chạy lệnh. Các việc này có thể làm mất kết nối hoặc lộ mật khẩu, và Device MCP không có bước xác nhận.

## 3. Danh sách tool

Tên theo kiểu `self.*` của firmware ESP32, để cấu hình theo tên trên server dùng chung được. LLM thấy tên đã đổi dấu chấm thành gạch dưới, ví dụ `self_timer_start`.

| Tool | Tham số | Màn hình lúc trả lời |
| --- | --- | --- |
| `self.get_device_status` | không | giữ nguyên |
| `self.audio_speaker.set_volume` | `volume` 0–100 **hoặc** `delta` −100…100 | mức màu dâng, số phần trăm |
| `self.screen.set_brightness` | `brightness` 5–100 **hoặc** `delta` −100…100 | như trên, màu cột độ sáng |
| `self.screen.open` | `screen`: `home`, `apps`, `pins`, `weather`, `timer`, `calendar`, `reminder`, `todo`, `music`, `news`, `settings` | chuyển màn |
| `self.screen.sleep` | không | màn chờ, sau khi hết phiên |
| `self.timer.start` | `seconds` 1–10800, `name` (tùy chọn) | số phút lớn, tên hẹn giờ |
| `self.timer.update` | `id` 1–3 (tùy chọn), `add_seconds` và/hoặc `paused` | thời gian còn lại |
| `self.timer.cancel` | `id` 1–3 (tùy chọn) hoặc `all` | giữ nguyên |
| `self.reminder.create` | `text`, kèm `in_minutes` **hoặc** `time` + `date` / `repeat`; `wake_up` (tùy chọn): đặt làm [báo thức](giao-dien.md#báo-thức-và-bản-tin-buổi-sáng) | giữ nguyên |
| `self.reminder.list` | không | giữ nguyên |
| `self.reminder.update` | `id` (tùy chọn), `text`, `wake_up` và/hoặc giờ như trên | giữ nguyên |
| `self.reminder.cancel` | `id` (tùy chọn), `next_only`; hoặc `all` | giữ nguyên |
| `self.todo.add` | `text` | giữ nguyên |
| `self.todo.list` | không | giữ nguyên |
| `self.todo.complete` | `id` (tùy chọn), `done` (`false` là đưa về chưa xong); hoặc `all` | giữ nguyên |
| `self.todo.remove` | `id` (tùy chọn) hoặc `all` | giữ nguyên |
| `self.alert.dismiss` | `snooze_minutes` 1–180 (tùy chọn) | tắt màn chuông |
| `self.wake_word.set_enabled` | `enabled` | giữ nguyên |
| `self.do_not_disturb.set` | `enabled`, `minutes` 1–1440 (tùy chọn, bỏ trống là tới giờ kết thúc đã chọn, mặc định 6 giờ sáng) | giữ nguyên |
| `self.weather.get` | `day` 0–7, mặc định 0 là hôm nay | cảnh dự báo của ngày đó |
| `self.calendar.lookup` | `date` (dương, `YYYY-MM-DD`) hoặc `lunar` (`15/7`, lần tới, không tính tháng nhuận); bỏ trống là hôm nay | giữ nguyên |

Quy ước chung:

- **`delta`** để "to lên một chút" chỉ tốn một lần gọi. ESP32 phải hỏi trạng thái rồi mới đặt, tức thêm một vòng LLM. Truyền cả hai hoặc không truyền gì là lỗi. Kết quả vượt biên thì kẹp lại, không báo lỗi.
- **`id` bỏ trống** thì chọn hẹn giờ duy nhất. Có từ hai cái thì trả lỗi kèm danh sách, để LLM chọn lại hoặc hỏi người dùng.
- Không có tool liệt kê hẹn giờ: `get_device_status` đã trả về.
- "Báo lại sau 5 phút" = `alert.dismiss` với `snooze_minutes`.
- Mọi thay đổi đều lưu như khi chỉnh bằng tay (`save = true`).

### Mô tả gửi cho LLM

Viết tiếng Anh như các tool sẵn có. Đây là phần quyết định LLM chọn đúng tool.

| Tool | `description` |
| --- | --- |
| `self.get_device_status` | Current state of this panel: volume, brightness, wake word, do not disturb, Wi-Fi signal, open screen, running timers with their ids and seconds left, and any ringing alert. Use it to answer questions about the panel, including how long a timer has left. |
| `self.audio_speaker.set_volume` | Set the speaker volume. Pass `volume` for an exact level, or `delta` for "louder"/"quieter" (use 15 when the user gives no amount). Pass exactly one. No need to read the status first. |
| `self.screen.set_brightness` | Set the screen brightness. Pass `brightness` for an exact level, or `delta` for "brighter"/"dimmer" (use 20 when the user gives no amount). Pass exactly one. |
| `self.screen.open` | Show a screen on the panel. Only when the user asks to see or open it. |
| `self.screen.sleep` | Dim the panel to its clock screen once this conversation ends. Also call `handle_exit_intent` in the same turn. |
| `self.timer.start` | Start a countdown on the panel, up to 3 hours, at most 3 at once. For "in 10 minutes" or "time my eggs". Not for a clock time or a date: use `self.reminder.create`. |
| `self.timer.update` | Add or remove time (`add_seconds`, may be negative), pause or resume a running timer. Omit `id` when only one timer exists. |
| `self.timer.cancel` | Cancel a running timer, or all of them. Omit `id` when only one timer exists. To stop one that is already ringing, use `self.alert.dismiss`. |
| `self.reminder.*`, `self.todo.*` | xem bảng cuối `tool_reminder.c`, `tool_todo.c` |
| `self.alert.dismiss` | Stop the timer or reminder alert that is showing now. For "remind me again in 10 minutes", pass `snooze_minutes`. |
| `self.wake_word.set_enabled` | Turn listening for the wake word on or off. When it is off, the user has to tap the microphone to talk. |
| `self.do_not_disturb.set` | Turn do not disturb on or off. While it is on, reminders show silently; alarms and timers still ring. Pass `minutes` only if the user says how long; otherwise it lasts until the end time set on the panel, normally 06:00. |
| `self.weather.get` | Forecast for the place set on this panel: `day` 0 is today, up to 7 days ahead. It cannot look up other places. |
| `self.calendar.lookup` | Convert between the solar and Vietnamese lunar calendars, with weekday, holiday and days from today. Never work out lunar dates yourself. Pass `date` for a solar date, `lunar` for the next time a lunar date occurs (Tet is 1/1), or nothing for today. |

### Kết quả trả về

- **Lệnh** trả một câu tiếng Việt ngắn, nêu trạng thái **sau khi làm**: `Âm lượng 45%.`, `Hẹn giờ 2 "Nướng bánh" còn 25:00.` Dùng câu thường vì server chỉ đọc thẳng được văn bản, bỏ qua chuỗi bắt đầu bằng `{` hoặc `[`.
- **Tra cứu** (`get_device_status`, `weather.get`, `calendar.lookup`) trả JSON gọn:

```json
{"volume":45,"brightness":80,"wake_word":true,"do_not_disturb":false,"wifi":{"connected":true,"signal":"strong"},
 "screen":"home","timers":[{"id":1,"name":"Luộc trứng","left_seconds":430,"paused":false}],"alert":null}
```

```json
{"place":"Hà Nội","date":"2026-12-23","weekday":"Thứ tư","now":17,"high":22,"low":16,
 "summary":"Nhiều mây. Mưa từ 15:00 đến 19:00","rain":["15:00-19:00"],
 "hours":[{"at":"12:00","temp":21,"rain_chance":10},{"at":"15:00","temp":20,"rain_chance":70}],"age_minutes":12}
```

```json
{"date":"2027-02-06","weekday":"Thứ bảy","lunar":{"day":1,"month":1,"leap_month":false,"year":"Đinh Mùi","day_name":"Bính Thìn"},
 "event":"Mùng 1 Tết","days_from_today":46}
```

`hours` cách nhau 3 giờ. `now` chỉ có ở hôm nay. Không trả tên Wi-Fi, IP hay Device ID: kết quả tool được gửi tới nhà cung cấp LLM và nằm trong lịch sử hội thoại.

- **Lỗi** trả `result` có `isError: true` và một câu giải thích. **Không** dùng `error` của JSON-RPC cho lỗi nghiệp vụ, vì server bỏ nội dung của nó và LLM chỉ thấy mã `device_tool_error`.

| Tình huống | Nội dung |
| --- | --- |
| Đủ ba hẹn giờ | `Đã đủ 3 hẹn giờ: 1 "Luộc trứng" còn 07:10, 2 …` |
| Nhiều hẹn giờ mà thiếu `id` | `Có 2 hẹn giờ, cần id: 1 "Luộc trứng" còn 07:10, 2 …` |
| Chưa chọn nơi | `Panel chưa chọn nơi xem thời tiết.` Đồng thời mở màn chọn nơi |
| Dự báo quá 24 giờ hoặc chưa có | `Chưa lấy được dự báo.` |

### Lời nhắc

- **Panel tự tính ngày.** LLM chỉ chuyển lời người dùng: `date` nhận `today`, `tomorrow`, `mon`…`sun` hoặc `YYYY-MM-DD`; `repeat` nhận `none`, `daily`, `weekdays` hoặc `mon,thu`. Không có `date` thì lấy lần tới của giờ đó. Kết quả luôn nêu đủ thứ, ngày, giờ để LLM đọc lại.
- **`time` đổi mọi lần lặp, `in_minutes` chỉ dời lần tới.** `next_only` bỏ riêng lần tới.
- **Đang reo vẫn nằm trong `/data/reminders`** tới khi được tắt, nên mất điện giữa chừng thì bật lại reo tiếp. Panel tắt lúc đến giờ thì bật lại cũng reo, kèm "2 giờ trước"; lỡ nhiều lần lặp thì chỉ reo lần gần nhất.
- **Đang không làm phiền** vào lúc sẽ nhắc thì kết quả nói rõ là không kêu chuông, để người dùng biết mà đặt báo thức hoặc hẹn giờ thay.
- Panel chưa có giờ đúng, không lưu được hoặc ngày sau năm 2037 thì từ chối đặt. Bỏ mà không lưu được thì lời nhắc vẫn còn. Các luật này nằm trong `reminder.c`, dùng chung với trang web.

## 4. Luồng gọi

```mermaid
sequenceDiagram
    participant L as LLM
    participant S as vela-server
    participant P as Luồng phiên (session.c)
    participant U as Luồng LVGL (device_panel.c)
    S->>P: initialize, tools/list (ngay sau hello)
    P-->>S: 24 tool
    L->>S: self_timer_start(600, "Luộc trứng")
    S->>P: mcp tools/call id=7
    P->>U: đặt vào hộp thư, một chỗ
    U->>U: countdown_start + answer_level
    U-->>P: kết quả, đánh thức poll
    P-->>S: mcp result id=7
    S->>L: kết quả
    S->>P: tts:start, lời đáp
```

- `countdown`, `home_show`, `answer_*` **chỉ chạy được trên luồng LVGL**, nên luồng phiên không được tự gọi. Luồng phiên không chờ: nhận kết quả qua pipe `wake` sẵn có, nên socket và micro vẫn chạy.
- Hộp thư một chỗ là đủ vì server chạy các lần gọi trong một lượt lần lượt.
- `id` của server đếm lại từ 1 ở mỗi phiên. Hộp thư phải kèm **số thứ tự phiên**, nếu không kết quả muộn của phiên cũ sẽ bị gửi làm kết quả phiên mới.
- Hình trả lời hiện lúc `VOICE_THINKING`, giữ suốt lúc đọc, và `talk.c` tự xóa khi nghe tiếp. Không cần sửa `talk.c`.

### Phần mã

| File | Việc |
| --- | --- |
| `src/voice/mcp.c`, `mcp.h` | đọc `initialize`, `tools/list`, `tools/call`; dựng phản hồi; hộp thư |
| `src/ui/talk/device_tools.c`, `.h` | danh sách tool, kiểm tham số, chạy và chờ kết quả. Không gọi LVGL nên test được |
| `src/ui/talk/tool_*.c`, `tool.h` | mỗi tệp một nhóm: việc làm và bảng tool (tên, mô tả, schema, hàm) |
| `src/ui/talk/device_panel.c` | lấy lệnh từ hộp thư, phần việc cần LVGL, hoãn nghỉ màn |
| `src/voice/session.c`, `voice.h` | chuyển message và gửi kết quả |
| `src/audio/chime.c`, `src/ui/clock/alert.c` | chuông |
| `tests/test_mcp.c`, `test_device_tools.c`, `test_session.c`, `mock_server.py` | test |

Thêm tool: viết một hàm và một dòng trong bảng cuối tệp `tool_*.c` của nhóm đó, rồi thêm ca vào `test_device_tools.c`.

Phản hồi MCP phải cấp phát theo độ dài, vì bộ đệm trong `send_text()` chỉ dành cho lệnh ngắn. Danh sách tool dưới 10 KB, dưới trần khung mặc định 64 KB của server, nên không cần phân trang.

## 5. Những chỗ dễ sai

1. **Nghỉ màn phải hoãn.** Đang thoại thì `talk.c` chặn màn chờ, và lúc phiên đóng lại gọi `screensaver_hide()`. Tool chỉ đặt cờ; `device_panel.c` gọi `screensaver_show()` sau khi phiên đã về `VOICE_IDLE` và `talk.c` đã xử lý xong.
2. **Đừng đặt kiểu trả kết quả là "không đọc" cho panel.** Khi đó server không gửi `tts:start`, và panel đứng ở "Đang nghĩ" tới khi có câu mới hoặc hết 60 giây. "Đọc nguyên kết quả" cũng bị như vậy khi tool lỗi. Giữ mặc định: LLM diễn đạt rồi đọc.
3. **Một tool sai làm mất tất cả.** Trùng tên hoặc thiếu `inputSchema` thì server bỏ cả danh sách. Test phải kiểm toàn bộ bảng.
4. **Kiểm tham số ở firmware.** LLM có thể truyền sai kiểu hoặc ngoài khoảng dù schema đã ghi. Tên hẹn giờ cắt đúng ranh giới UTF-8 cho vừa 64 byte, bằng `utf8_append`.
5. **Tắt từ đánh thức** có tác dụng sau khi phiên kết thúc. Lời đáp phải nói rõ cách gọi lại là chạm nút micro.

## 6. Khi cấu hình Agent

| Việc | Vì sao |
| --- | --- |
| Không cấp quyền lời nhắc của server cho Agent của panel | LLM sẽ thấy hai bộ tool trùng việc. Lời nhắc của server không tới được panel lúc rảnh, vì panel không có `features.reminders` và kênh đánh thức |
| Chỉ để một nguồn thời tiết | Agent có thêm tool thời tiết qua External MCP thì lời đáp có thể lệch với số trên màn hình |

## 7. Còn phải kiểm

Test đã phủ: liệt kê, gọi, tham số sai, tool lạ, kết quả muộn của phiên cũ. Bản sim với server giả đã chạy đúng cả lệnh lẫn hình. Còn lại:

| Việc | Xong khi |
| --- | --- |
| LLM chọn tool | nối `vela-server` thật, nói các câu mẫu dưới đây: đúng tool, đúng hình |
| Chuông, hẹn giờ, tắt chuông | trên bo: đặt, thêm, dừng, hủy, reo có tiếng, nói "tắt đi" thì tắt |
| Chuông khi đang chờ từ đánh thức | trên bo: chuông rõ tiếng, từ đánh thức vẫn nhận sau đó |
| Thời tiết | lời đáp và màn hình cùng một số |

Câu mẫu để thử chọn tool: "to lên chút", "âm lượng 30", "tối màn hình lại", "hẹn 10 phút luộc trứng", "thêm 5 phút", "còn bao lâu nữa", "hủy cái nướng bánh", "tắt chuông đi", "7 giờ sáng mai nhắc tôi mang ô", "ngày nào cũng nhắc uống thuốc lúc 6 giờ tối", "6 rưỡi sáng thứ hai đến thứ sáu đánh thức tôi" (`wake_up`), "hôm nay khỏi nhắc uống thuốc" (`next_only`), "nhắc lại sau 10 phút" (cả năm đều **không** được gọi `timer.start`), "mai có mưa không", "rằm tháng bảy là ngày nào", "thời tiết Đà Lạt" (phải nói là không tra được), "mở lịch".

## 8. Chưa chốt

| Vấn đề | Đề xuất |
| --- | --- |
| Relay: có cho trợ lý bật tắt không, và đang nối tải gì | Chưa làm. Nghe nhầm một câu là đóng điện cho tải thật, và phần mềm không biết relay có đóng thật không khi bo chỉ cấp điện qua USB. Nếu làm: `self.relay.set` chỉ xuất hiện khi người dùng đã đặt tên relay trong Cài đặt (ví dụ "đèn hiên"), tắt khi khởi động, không dùng cho tải sinh nhiệt hoặc động cơ |

## Nguồn đối chiếu

- Server: [Flow 07](../../../docs/flows/07-device-mcp.md), [hướng dẫn MCP](../../../docs/guides/mcp.md), `crates/vela-server/src/tools/device_mcp/`, `session/actor/mcp.rs`, `session/actor/tools/round.rs`.
- Giới hạn mặc định của server: 8 lần gọi mỗi vòng, 4 vòng mỗi lượt, tổng 30 giây cho tool.
- Panel: [kien-truc.md](kien-truc.md), [giao-dien.md](giao-dien.md#trả-lời-bằng-hình), [phan-cung.md](phan-cung.md#relay-và-rs485).
