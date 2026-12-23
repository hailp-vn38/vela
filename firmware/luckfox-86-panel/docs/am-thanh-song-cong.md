# Thiết kế: thu và phát cùng lúc, khử vọng, đánh thức khi có nhạc

**Trạng thái: đề xuất, chưa triển khai, chưa đo trên bo.** Hành vi hiện tại nằm ở [kien-truc.md](kien-truc.md#âm-thanh).

Ký hiệu nguồn: **[S]** mã SDK hoặc kernel của Luckfox, **[T]** đã thử trong container build, **[?]** suy luận, phải đo trên bo.

## Mục tiêu

1. Nói "Alexa" đánh thức được panel khi loa đang phát nhạc.
2. Nói "Alexa" ngắt được câu trả lời đang đọc, không cần chạm.
3. Về sau: nói chen thẳng vào câu trả lời, không cần từ đánh thức.

Không thuộc thiết kế này: nguồn nhạc và cách tải nhạc (hiện chỉ có dữ liệu giả `demo_music`), khử ồn bằng NPU, thay model từ đánh thức.

## Quyết định

| Việc | Chọn | Lý do |
| --- | --- | --- |
| Tham chiếu loa | Loopback số của I2S, `Mode2` | Cùng xung nhịp với micro, không phải tự căn thời gian |
| Khử vọng (AEC) và triệt vọng dư (AES) | `libaec_bf_process` của Rockchip | Có sẵn trong SDK cho dòng chip này, chạy trên CPU |
| Khử ồn (ANR), tự chỉnh độ lớn (AGC) | Tắt lúc đầu | Dễ làm méo giọng hoặc khuếch đại vọng; chỉ bật khi đo thấy ASR tốt hơn |
| Beamforming, DOA | Không dùng | Bo chỉ có một micro |
| Tần số thiết bị | 48 kHz cả thu và phát | Phần cứng buộc hai chiều cùng tần số; 16 kHz làm nhạc đục; 48 chia 16 vừa đúng 3 |
| Đường phát | Một bộ trộn, một `aplay` | Tham chiếu liền mạch, nhạc và lời đọc không tranh thiết bị |
| Khi nghe lệnh | Tạm dừng nhạc | Lời hát còn sót có thể bị nhận thành lệnh hoặc làm VAD không thấy hết câu |

## Luồng âm thanh

```
nhạc ──► âm lượng nhạc ─┐
TTS ───► âm lượng loa ──┼─► trộn, chặn đỉnh ─► aplay 48 kHz ─► codec ─► loa
chuông, "ting" ─────────┘                          │
                                                   │ loopback Mode2
micro ─► kênh trái ─┐                              ▼
                    ├─► arecord 48 kHz, 2 kênh ◄─ kênh phải
                    ▼
             hạ 48 → 16 kHz (cả hai kênh)
                    ▼
                AEC ─► AES ─┬─► dò "Alexa"
                            └─► Opus 60 ms ─► server
```

### Tham chiếu loa

Driver `rockchip_i2s_tdm.c` có control `I2STDM Digital Loopback Mode` với bốn giá trị `Disabled`, `Mode1`, `Mode2`, `Mode2 Swap` [S]. Theo chú thích trong `rockchip_i2s_tdm.h`, ở `Mode2`:

- kênh trái lấy từ codec, là `MIC0` của bo;
- kênh phải lấy từ kênh phải đang phát ra.

Điểm cần giữ:

- Tham chiếu nằm **sau** âm lượng phần mềm, nên đổi âm lượng không làm AEC sai.
- Tham chiếu nằm **trước** DAC và ampli, nên không chứa phần méo của loa. AEC không khử được phần méo đó.
- Loa chỉ có một và tham chiếu chỉ có kênh phải: trộn mọi thứ về mono rồi ghi giống nhau ra hai kênh.
- Mở thẳng `hw:0,0` với 2 kênh. Để lớp `plug` đổi về 1 kênh như hiện nay thì tiếng loa có thể bị trộn vào micro [?].
- Đặt lại `Mode2` mỗi lần mở thiết bị thu, vì chưa biết giá trị có giữ được qua lần đóng mở hay không [?].

### Bộ trộn

- Một luồng phát duy nhất, nhận ba nguồn: nhạc, TTS, tiếng báo. Mỗi nguồn có hàng đợi và âm lượng riêng.
- Opus giải mã thẳng ra 48 kHz, không cần đổi mẫu cho TTS. Mẫu của `chime.c` tính theo `MIC_RATE`, phải đổi sang 48 kHz.
- Chặn đỉnh sau khi trộn, để tổng các nguồn không vỡ tiếng.
- Ngắt lời chỉ xóa hàng đợi TTS, không dừng `aplay`. Phần đã nằm trong bộ đệm (tối đa 120 ms, cộng pipe) vẫn phát nốt.
- "Loa đã phát hết" không còn suy ra từ việc `aplay` thoát. Tính bằng số mẫu đã ghi, cộng độ trễ bộ đệm.
- Không có nguồn nào thì đóng `aplay`.

### Khối khử vọng

- Đầu vào 16 kHz, xen kẽ micro rồi tham chiếu. Thứ tự này phải khai báo rõ trong `Array_list`, vì mặc định của SDK dành cho mảng nhiều micro [S].
- Bật `EN_Fastaec | EN_AES`. Phải tự gán `model_bf_en`: giá trị mặc định trong header lại bật DOA, AINR và ANR [S].
- Khung xử lý dự kiến 256 mẫu (16 ms) [?]. Khung micro 960 mẫu không chia hết cho 256, nên cần một bộ đệm nối giữa hai bên.
- Khi loa im hẳn và phần vọng đã tắt thì bỏ qua khối này để đỡ CPU, nhưng vẫn giữ trạng thái bộ lọc.
- Từ đánh thức lấy tiếng sau AEC. Nếu AES làm giảm tỷ lệ nhận "Alexa" thì tắt AES khi chờ từ đánh thức.

Về thư viện:

- Bản `lib32/*.a` liên kết tĩnh được với toolchain trong `docker/` [T].
- **Thư viện kiểm tra CPU và chỉ chạy trên chip Rockchip.** Trong container ARM nó báo `rockchip cpu no match!!!` rồi thoát [T]. Vì vậy bản sim và test trong container không dùng được: các bản này để khối khử vọng đi thẳng, chất lượng chỉ đo được trên bo.
- Thư mục `common_algorithm` có LICENSE kiểu BSD 3 điều khoản của Rockchip [S]. Khi thêm vào phải ghi trong [THIRD_PARTY.md](../THIRD_PARTY.md). Mã nguồn thuật toán không có, nên không tự sửa lỗi được.

## Đánh thức và phiên thoại

| Lúc | Nhạc | Micro |
| --- | --- | --- |
| Rảnh, không nhạc | – | Dò "Alexa", bỏ qua AEC |
| Đang phát nhạc | Bình thường | AEC, dò "Alexa"; không gửi gì ra khỏi panel |
| Vừa nghe "Alexa" | Hạ dần trong 50–100 ms rồi tạm dừng | Giữ tiếng nói trong lúc kết nối, như hiện nay |
| `CONNECTING`, `LISTENING`, `THINKING` | Dừng | Gửi, hoặc giữ lại khi đang kết nối |
| `SPEAKING` | Dừng | Dò "Alexa", không gửi |
| Hết phiên | Phát tiếp | Dò "Alexa" |

- Nhớ nhạc bị dừng **do phiên thoại** hay **do người dùng**. Chỉ tự phát tiếp trường hợp đầu, và chỉ khi trong phiên không có lệnh dừng nhạc.
- Phiên không mở được, hoặc bị coi là nhận nhầm (`WAKE_QUIET_S`), thì nhạc cũng phát tiếp. Khi đang có nhạc nên rút ngắn thời gian chờ này, để một lần nhận nhầm không làm im nhạc 15 giây.
- Chạm nút cho kết quả giống từ đánh thức, và luôn là đường dự phòng.
- Nghe "Alexa" lúc `SPEAKING` thì làm như chạm nút: gửi `abort`, bỏ tiếng tới `tts stop`, rồi nghe tiếp. Cách này không cần đổi gì ở server.

### Bài hát hoặc câu trả lời có chữ "Alexa"

AEC khử phần lớn, nhưng vẫn có thể nhận nhầm. Khi đo thấy xảy ra thì chạy thêm một bộ dò trên kênh tham chiếu, và bỏ qua nếu hai bên cùng báo trong khoảng 0,5 giây. Việc này cần hai thể hiện của `wake_word.cc` (đang dùng biến tĩnh) và tốn thêm CPU, nên không làm trước.

### Nói chen không cần từ đánh thức

Chỉ làm sau khi hai mục tiêu đầu đã đạt:

- Panel gửi `features.aec = true` và tiếp tục gửi micro lúc `SPEAKING`.
- Server bật cả `barge_in.enabled` và `barge_in.trust_client_aec_feature` (mặc định đều tắt).
- Không báo `aec: true` trước khi đo đạt: vọng còn sót sẽ làm trợ lý tự ngắt lời mình.

## Chỗ phải sửa

| File | Việc |
| --- | --- |
| `src/audio/pcm.h`, `pcm_board.c`, `pcm_sim.c` | 48 kHz, thu 2 kênh, đặt `Mode2`; bỏ `aplay` riêng của `pcm_chime()` |
| `src/audio/mixer.c` (mới) | Trộn các nguồn, âm lượng từng nguồn, chặn đỉnh, biết khi nào phát hết |
| `src/audio/echo.c` (mới) | Hạ tần số, bộ đệm khung, gọi thư viện; bản sim và test đi thẳng |
| `src/audio/mic.c` | Lấy tiếng từ `echo.c`; bỏ `mic_wait_closed()` |
| `src/audio/speaker.c`, `chime.c` | Đưa tiếng vào bộ trộn thay vì tự mở thiết bị |
| `src/voice/session.c` | Vẫn thu lúc `SPEAKING`, "Alexa" ngắt lời, dừng và phát tiếp nhạc |
| `CMakeLists.txt`, `scripts/fetch-deps.sh` | Tải và liên kết thư viện, chỉ cho bản `board` |

## Thứ tự làm

Mỗi bước dừng lại nếu không đạt, vì bước sau dựa vào nó. Các ngưỡng là mục tiêu ban đầu, chỉnh lại sau lần đo đầu tiên.

1. **Đo loopback.** Thu 2 kênh 48 kHz trong lúc phát một đoạn tiếng.
   → Kênh trái là micro, kênh phải trùng tiếng đã phát, độ trễ giữa hai kênh lệch không quá 1 ms qua 10 lần mở lại.
2. **Đo AEC ngoài ứng dụng.** Chương trình nhỏ đọc file đã thu, ghi file đã khử vọng.
   → Vọng giảm ít nhất 20 dB ở âm lượng 60%, dùng dưới 25% CPU.
3. **Đổi đường âm thanh.** 48 kHz, bộ trộn, `echo.c`. Chưa đổi hành vi phiên.
   → `tests/run.sh` đạt; hội thoại thường không kém trước; giao diện không giật; tổng CPU dưới 70%.
4. **"Alexa" lúc đang đọc và lúc có nhạc.**
   → Đạt bảng đo bên dưới.
5. **Nói chen qua server** (tùy chọn).
   → 30 phút đọc liên tục trong phòng yên, trợ lý không tự ngắt lời lần nào.

### Bảng đo ở bước 4

Mỗi ô nói "Alexa" 20 lần, dùng cả nhạc có lời và nhạc không lời.

| Âm lượng nhạc | Cách 1 m | Cách 3 m |
| --- | --- | --- |
| 30% | ≥ 19/20 | ≥ 18/20 |
| 60% | ≥ 18/20 | ≥ 16/20 |
| 100% | ghi lại | ghi lại |

Thêm: phát nhạc liên tục 3 giờ, nhận nhầm không quá 1 lần mỗi giờ. Đo cùng bảng khi tắt AEC để biết AEC giúp được bao nhiêu. Model luyện bằng tiếng Anh, nên phải đọc "Alexa" kiểu Anh, kẻo lẫn lỗi phát âm với lỗi khử vọng.

## Rủi ro

| Rủi ro | Dấu hiệu | Xử lý |
| --- | --- | --- |
| Loa méo ở âm lượng lớn | Vọng còn nhiều chỉ khi mở to | Giới hạn âm lượng tối đa, hoặc cắt bớt âm trầm |
| Micro bị quá mức do loa ở gần | Sóng thu bị cắt đỉnh | Giảm `ADC MIC Left Gain` và `ADC ALC Left`, đo lại từ đánh thức |
| Một nhân CPU không đủ | Giật hình, `arecord` mất mẫu | Tắt AES khi chờ; giảm hiệu ứng ở màn nhạc |
| Loopback không chạy như chú thích của driver | Kênh phải im hoặc sai | Thử `Mode2 Swap`; nếu không được thì lấy tham chiếu từ bộ trộn và tự căn độ trễ |
| Thư viện không khởi tạo được hoặc khử kém | Bước 2 không đạt | SpeexDSP: mã mở, C, chạy được cả trên máy tính. Sau đó mới tới WebRTC AEC3, nặng và khó tích hợp hơn |

## Chưa quyết định

- **Nguồn nhạc**: panel tự tải, hay server gửi xuống. Ảnh hưởng tới bộ giải mã, bộ đệm và CPU còn lại, không đổi phần khử vọng.
- **Nhạc lúc trợ lý đọc**: thiết kế này cho dừng hẳn. Có thể đổi sang phát nhỏ nếu AEC đo tốt.

## Nguồn

- [Driver I2S](https://github.com/LuckfoxTECH/luckfox-pico/blob/main/sysdrv/source/kernel/sound/soc/rockchip/rockchip_i2s_tdm.c) và [chú thích các chế độ loopback](https://github.com/LuckfoxTECH/luckfox-pico/blob/main/sysdrv/source/kernel/sound/soc/rockchip/rockchip_i2s_tdm.h)
- [Thư viện `rkaudio_algorithms`](https://github.com/LuckfoxTECH/luckfox-pico/tree/main/media/common_algorithm/common_algorithm/audio/rkaudio_algorithms): header, cấu hình mẫu, tài liệu chỉnh tham số
- [Phần cứng của bo](phan-cung.md#âm-thanh), [giao thức thoại](../../../docs/reference/websocket-protocol-v1.md)
