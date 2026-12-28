# Tính năng và cách dùng

Hướng dẫn cho người dùng panel Luckfox Pico 86, theo firmware ngày 28/12/2026. Kích thước, màu và ảnh đầy đủ các màn: [giao-dien.md](giao-dien.md).

Các tính năng dưới đây đã chạy trên bản sim (máy tính), **chưa chạy trên panel thật**.

## Tóm tắt

| Tính năng | Làm được gì | Mở bằng tay | Nói thử |
| --- | --- | --- | --- |
| [Trợ lý](#nói-chuyện-với-trợ-lý) | hỏi đáp, điều khiển panel | nút micro | "Alexa" |
| [Báo thức](#báo-thức-và-bản-tin-buổi-sáng) | nhạc to dần, màn sáng dần, rồi đọc bản tin | không có, chỉ đặt bằng giọng nói | "6 rưỡi sáng mai đánh thức tôi" |
| [Lời nhắc](#lời-nhắc) | tối đa 16 cái (tính cả báo thức), lặp theo thứ | nhà "Lời nhắc" | "7 giờ sáng mai nhắc tôi mang ô" |
| [Việc cần làm](#việc-cần-làm) | tối đa 32 việc, không có giờ và không reo | nhà "Cần làm" | "Thêm mua sữa vào việc cần làm" |
| [Hẹn giờ](#hẹn-giờ) | tối đa 3 cái, mỗi cái đến 3 giờ | nhà "Hẹn giờ" | "Hẹn 10 phút luộc trứng" |
| [Nhạc](#nhạc) | tìm và phát từ YouTube Music, có lời bài hát | nhà "Nhạc" | "Mở bài Lạc Trôi" |
| [Thời tiết](#thời-tiết) | 24 giờ tới và bảy ngày | chạm nhiệt độ ở màn chính | "Chiều nay có mưa không?" |
| [Lịch](#lịch) | dương, âm, ngày lễ | chạm dòng ngày ở màn chính | "Rằm tháng này là ngày nào?" |
| [Âm lượng, độ sáng](#cài-đặt) | chỉnh từng mức | màn ghim hoặc Cài đặt | "Nhỏ tiếng lại" |
| [Màn chờ](#màn-chờ) | đồng hồ lớn, đèn nền giảm | ô "Nghỉ" ở màn ghim (phải tự ghim) | "Tắt màn hình" |

"Nhà" là các ngôi nhà ở màn ứng dụng. Các câu nói chỉ là ví dụ, nói cách khác cũng được.

**Cần mạng hay không**

| Cần | Tính năng |
| --- | --- |
| `vela-server` | trợ lý, đặt lời nhắc và báo thức, đọc bản tin |
| Internet | nhạc, lời bài hát, thời tiết |
| Không cần mạng | lịch, hẹn giờ bằng tay, reo lời nhắc và báo thức đã đặt (không có nhạc thì kêu chuông) |

## Thiết lập lần đầu

Cài firmware lên bo: xem [README](../README.md#cài-lên-bo). Khi chưa có địa chỉ server, panel tự mở phần thiết lập. Màn đầu có nút **VI | EN** để chọn ngôn ngữ:

1. Chọn Wi-Fi và nhập mật khẩu.
2. Nhập địa chỉ `vela-server`, ví dụ `192.168.1.10:8000`. Panel thử nối ngay.
3. Nếu hiện mã sáu số, nhập mã đó trên trang quản trị của server. Panel tự chuyển sang "Xong rồi".
4. Chọn nơi ở để có thời tiết: **Cài đặt → Nơi ở và ngôn ngữ**.

Server cũng phải được cấu hình cho panel truy cập, xem [README](../README.md#cài-lên-bo).

## Đi lại giữa các màn

| Màn ghim | Màn chính | Màn ứng dụng |
| --- | --- | --- |
| ![](giao-dien/anh/44-ghim.png) | ![](giao-dien/anh/01-chinh-chieu-mua.png) | ![](giao-dien/anh/43-ung-dung.png) |

- **Vuốt sang phải** từ màn chính: màn ghim. **Vuốt sang trái:** màn ứng dụng.
- **Về màn chính từ bất kỳ màn nào:** đặt ngón tay ở vạch sát đáy rồi vuốt lên.
- **Vuốt 2 ngón** lên, xuống, trái, phải: mở ứng dụng đã chọn cho hướng đó ở **Cài đặt → Màn hình → Vuốt 2 ngón**. Ban đầu cả bốn hướng đều trống.
- **Màn chính:** chạm dòng ngày để mở lịch, chạm nhiệt độ để mở thời tiết. Có nhạc, lời nhắc, hẹn giờ hoặc việc cần làm thì có ô riêng, chạm để mở.
- **Màn ứng dụng:** mỗi ngôi nhà là một ứng dụng. Tin tức và Lịch chỉ hiện khi đã có dữ liệu. Cài đặt luôn đứng cuối.
- **Màn ghim:** kéo dọc hai cột để chỉnh âm lượng, độ sáng. Chạm 5, 10, 15 hoặc 30 phút để hẹn giờ ngay. Chạm dấu cộng để ghim thêm. Giữ lâu để sửa: chạm một ô để bỏ, chạm "Xong" khi sửa xong.

## Nói chuyện với trợ lý

- **Bắt đầu:** nói "Alexa", hoặc chạm nút micro. Nút này chỉ hiện khi panel không nghe "Alexa", tức là khi đã tắt từ đánh thức hoặc đang phát nhạc. Đọc "Alexa" theo kiểu tiếng Anh; "a lếch xa" thường không nhận.
- **Hỏi tiếp:** trả lời xong panel nghe tiếp, không cần gọi lại. Không ai nói trong 60 giây thì cuộc trò chuyện kết thúc. Muốn kết thúc sớm thì chạm khi panel đang nghe.
- **Ngắt lời:** chạm khi trợ lý đang đọc. Chưa ngắt được bằng giọng nói.
- **Đang phát nhạc thì panel không nghe "Alexa"**, phải chạm nút micro. Nhạc im trong lúc nói chuyện.

Trợ lý điều khiển được panel:

| Việc | Ví dụ |
| --- | --- |
| Âm lượng | "Âm lượng 40", "To lên một chút" |
| Độ sáng | "Tăng độ sáng", "Để màn hình tối nhất" |
| Mở màn | "Mở lịch", "Về màn chính" |
| Nghỉ màn | "Tắt màn hình đi" |
| Hẹn giờ | "Hẹn 25 phút nướng bánh", "Thêm 5 phút", "Tạm dừng hẹn giờ" |
| Lời nhắc, báo thức | "Tôi đang có những báo thức nào?", "Đổi báo thức sang sáu giờ" |
| Việc cần làm | "Thêm mua sữa vào việc cần làm", "Tôi còn việc gì?", "Mua sữa xong rồi" |
| Khi đang reo | "Tắt chuông", "Báo lại sau 10 phút" |
| Nhạc | "Tìm nhạc Trịnh", "Mở bài số 2", "Bài kế tiếp", "Tắt nhạc" |
| Thời tiết | "Ngày kia trời thế nào?" (chỉ ở nơi đã chọn) |
| Lịch | "Còn bao nhiêu ngày nữa đến Tết?" |
| Từ đánh thức | "Đừng nghe Alexa nữa" |
| Không làm phiền | "Đừng làm phiền", "Đừng làm phiền 2 tiếng", "Tắt không làm phiền" |

Trợ lý không đổi được Wi-Fi hay địa chỉ server, không khởi động lại và không xóa cài đặt. Các việc này phải làm bằng tay.

## Báo thức và bản tin buổi sáng

![Báo thức đang reo](giao-dien/anh/b1-bao-thuc.png)

- **Đặt:** "6 rưỡi sáng thứ hai đến thứ sáu đánh thức tôi nhé". Nói "đánh thức" để phân biệt với lời nhắc thường.
- **Khi reo:** nhạc to dần và màn sáng dần trong 60 giây. Âm lượng lên tới mức đã chọn, nhưng ít nhất 30 %. Không có nhạc sau 20 giây thì kêu chuông. Reo tối đa 10 phút.
- **Hoãn:** chạm "Ngủ thêm 10 phút".
- **Dậy:** chạm bất kỳ chỗ nào khác.

Tắt báo thức trong khoảng 4 đến 11 giờ sáng thì bản tin mở ra: ngày, ngày âm, thời tiết và tối đa ba lời nhắc còn lại trong ngày. Trợ lý đọc bản tin, rồi nghe tiếp 15 giây để bạn hỏi thêm. Không nối được server thì chỉ hiện chữ.

- Bản tin buổi sáng chưa đọc tin tức, và chưa chọn được bài nhạc báo thức.
- Panel mất điện mà lỡ báo thức quá 30 phút thì chỉ hiện như lời nhắc thường.

## Tin tức

![Chồng báo](giao-dien/anh/d1-chong-bao.png)

Mở bằng nhà **Tin tức** ở màn ứng dụng, hoặc nói "mở tin tức". Server lấy tin lúc 7:00 và 19:00, panel hỏi lại server mỗi 10 phút.

- **Chồng báo:** mỗi chủ đề một tờ, ghi tin mới nhất. Chạm một tờ để xem các tin của chủ đề đó.
- **Một tin:** vuốt ngang để đổi tin. Chạm góc giấy gấp để sang tin sau, hết chủ đề thì sang chủ đề kế.
- **Nghe:** chạm **Nghe** ở chồng báo để nghe hai tin mới nhất của mỗi chủ đề, hoặc chạm nút loa để nghe từ tin đang xem tới hết chủ đề. Có nút **Dừng** và **Tin sau**. Rời màn thì ngừng đọc.
- Dòng nhỏ màu đỏ dưới chữ "Tin tức" nghĩa là tin đã cũ: server lỡ một lượt lấy tin.

Panel chỉ có tiêu đề và tóm tắt, không có toàn văn. Chọn nguồn, chủ đề và giờ lấy tin ở trang quản trị.

## Lời nhắc

![Màn lời nhắc](giao-dien/anh/62-loi-nhac.png)

- **Đặt bằng giọng nói:** "30 phút nữa nhắc tôi tắt bếp", "8 giờ tối thứ ba và thứ năm nhắc tôi đi tập". Đặt bằng tay thì dùng [trang web của panel](#trang-web-của-panel).
- **Sửa bằng tay:** chạm một dải màu để mở, rồi chọn:
  - "Lùi 15 phút": bấm được nhiều lần.
  - "Bỏ nhắc": hoàn tác được trong 5 giây.
  - Lời nhắc lặp lại có "Bỏ lần này" (không hoàn tác được) và "Bỏ hẳn".
- **Đến giờ:** chuông reo 8 giây, rồi màn nhắc ở lại đến khi bạn chạm.

Khởi động lại panel thì lời nhắc và báo thức vẫn còn.

## Việc cần làm

![Màn việc cần làm](giao-dien/anh/g1-viec-can-lam.png)

- **Thêm, bỏ việc:** nói với trợ lý, hoặc dùng [trang web của panel](#trang-web-của-panel). Cả ba nơi dùng chung một danh sách.
- **Làm xong:** chạm vào việc đó. Chạm nhầm thì bấm "Hoàn tác" trong 5 giây.
- **Xem việc đã xong:** chạm dải xanh ở đáy; chạm một việc trong đó để đưa nó trở lại. Sang ngày mới thì dải này tự dọn, việc chưa xong vẫn còn.
- Còn việc thì màn chính có ô hồng ghi mấy việc đầu, chạm để mở.

Việc cần đúng giờ thì đặt [lời nhắc](#lời-nhắc).

## Không làm phiền

- **Khi đang bật:** đến giờ nhắc thì panel không kêu, không ngắt nhạc và không làm sáng màn; lời nhắc nằm trên màn đến khi bạn chạm. Tiếng ting khi gọi trợ lý cũng im. Tắt chế độ này thì lời nhắc đã qua không kêu bù.
- **Vẫn reo:** báo thức và hẹn giờ. Gọi "Alexa" và nghe nhạc vẫn như thường.
- **Bật, tắt:** ô "Không làm phiền" trong Cài đặt nhanh, công tắc "Im lặng ngay bây giờ" ở **Cài đặt → Không làm phiền**, bằng giọng nói, hoặc ô "Im lặng" ở màn ghim (phải tự ghim). Không nói bao lâu thì tự tắt vào giờ kết thúc kế tiếp, mặc định 6 giờ sáng.
- **Tự bật mỗi đêm:** **Cài đặt → Không làm phiền → Tự bật mỗi đêm**. Ngay dưới là chỗ chọn giờ bắt đầu, giờ kết thúc: mỗi lần chạm mũi tên đổi nửa tiếng, giữ thì chạy nhanh. [Trang web của panel](#trang-web-của-panel) chọn được cả phút lẻ. Mặc định tắt, giờ là 22:00 đến 06:00. Đang đêm mà tắt không làm phiền thì chỉ bỏ đêm đó.
- Đang bật thì có mặt trăng ở màn chính và màn chờ.

## Hẹn giờ

![Đang đếm](giao-dien/anh/56-dang-dem.png)

- **Đặt:** kéo dọc trên màn hẹn giờ, từ 1 phút đến 3 giờ. Cũng đặt được ở màn ghim hoặc bằng giọng nói.
- **Đang đếm:** kéo dọc để thêm bớt, tạm dừng được. Muốn đặt tên thì đặt bằng giọng nói hoặc trên trang web.
- **Hết giờ:** chuông kêu không nhỏ hơn mức âm lượng 30 %. Chạm để tắt.

Khởi động lại panel thì **mất** hẹn giờ.

## Nhạc

![Khám phá](giao-dien/anh/90-kham-pha.png)

- **Khám phá:** kéo ngang để xem bìa, chạm bìa để mở danh sách, chạm nút tròn để phát ngay. Kính lúp để tìm bài, mũi tên tròn để làm mới gợi ý.
- **Dừng, phát tiếp:** nút tròn ở ô nhạc trên màn chính, hoặc trong màn nhạc.
- **Lời bài hát:** chạm nút Lời hoặc chạm đĩa ở màn nhạc. Kéo để xem trước. Bài có mốc thời gian thì chạm một câu để hát từ câu đó. Kéo con thuyền để tua.
- **Bằng giọng nói:** nhạc bắt đầu khi cuộc trò chuyện kết thúc.

Không phải bài nào cũng có lời. Panel chưa ghi lại bài đã nghe. Nhạc cần `music-player` được cài cùng firmware.

## Thời tiết

![Thời tiết](giao-dien/anh/48-thoi-tiet-sap-mua.png)

- Dãy đồi là nhiệt độ 24 giờ tới. Kéo ngang để xem từng giờ, vệt mưa nằm ở giờ có mưa.
- Mặt nước là bảy ngày, số trên là cao nhất, số dưới là thấp nhất.
- **Đổi nơi:** chạm tên nơi hoặc bánh răng. "Nơi khác" để tìm theo tên, gõ không dấu được.

Số liệu lấy lại mỗi 30 phút từ Open-Meteo. Tọa độ nơi đã chọn được gửi tới dịch vụ này, không mã hóa.

## Lịch

![Lịch](giao-dien/anh/70-lich-hom-nay.png)

- Nửa trên là dương lịch, nửa dưới là âm lịch.
- Vuốt ngang để đổi ngày, "Hôm nay" để quay lại, biểu tượng lịch để xem cả tháng.
- Trong tháng: đĩa đỏ là ngày lễ được nghỉ, đĩa trăng là rằm, vòng tròn là mùng một. Lịch không gồm ngày nghỉ bù.

## Màn chờ

![Màn chờ](giao-dien/anh/28-cho-dem.png)

- Tự bật sau 60 giây không dùng. Hiện giờ, kèm hẹn giờ hoặc nhạc nếu có, và lời nhắc sắp tới.
- Ban ngày màn chờ lần lượt chạy ảnh, kèm giờ. Đang hẹn giờ hoặc phát nhạc thì không chạy ảnh. Chọn ở **Cài đặt → Màn chờ → Ảnh màn chờ**, hoặc trên [trang web của panel](#trang-web-của-panel):
  - **Phong cảnh:** panel tự tải 12 ảnh từ picsum.photos, cứ hai tiếng thêm một ảnh mới thay ảnh cũ nhất. "Thay bộ mới ngay" đổi cả bộ. Mất mạng thì chạy tiếp các ảnh đã tải.
  - **Album:** ảnh của bạn. Đây là lựa chọn có sẵn; album trống thì hiện đồng hồ.
  - **Đổi ảnh sau:** 30 giây, 5 phút, 30 phút hoặc 1 giờ.
- Muốn màn chờ chỉ hiện vài ảnh, hoặc một ảnh cố định: mở ảnh đó trong màn Album rồi bấm "Chọn cho màn chờ", hoặc bấm vào ảnh trên trang web rồi bấm "Dùng cho màn chờ". Bỏ chọn hết thì màn chờ lại chạy mọi ảnh.
- Chạm hoặc gọi trợ lý để trở lại.
- Đèn nền tối đa 30 %, ban đêm (22 giờ đến 6 giờ) 10 %.
- **Slogan:** đặt một câu tối đa 60 ký tự để hiện ở màn chờ, trong **Cài đặt → Màn chờ → Slogan** hoặc trên trang web. Bàn phím của panel không gõ được dấu tiếng Việt, muốn có dấu thì nhập trên trang web. Để trống thì không hiện.
- Thời gian chờ và độ sáng đổi ở **Cài đặt → Màn chờ**.

## Cài đặt

| Cài đặt nhanh | Cài đặt đầy đủ |
| --- | --- |
| ![](giao-dien/anh/f1-3-da-mo.png) | ![](giao-dien/anh/80-cai-dat.png) |

**Cài đặt nhanh:** vuốt từ trên xuống, như trên điện thoại. Ở màn chính bắt đầu từ đâu cũng được; ở màn khác đặt ngón tay sát mép trên, chỗ có vạch nhỏ. Có Wi-Fi, bật tắt "Alexa", [không làm phiền](#không-làm-phiền), nghỉ màn ngay, âm lượng và độ sáng. Vuốt lên, hoặc chạm phần còn hở bên dưới, để đóng.

**Cài đặt đầy đủ:** chạm bánh răng trong tấm cài đặt nhanh, chạm nhà "Cài đặt" ở màn ứng dụng, hoặc nói "mở cài đặt".

Cài đặt có tám nhóm, mỗi dòng ghi sẵn trạng thái chính. Chạm để mở một nhóm. Ô có mũi tên thì mở màn khác, ô có công tắc thì bật tắt, thanh tô màu thì kéo.

| Nhóm | Có gì |
| --- | --- |
| Mạng | đổi Wi-Fi, [trang web của panel](#trang-web-của-panel), cường độ sóng |
| Âm thanh | âm lượng, tiếng ting khi nối, loa Bluetooth (khi panel có Bluetooth) |
| Trợ lý | bật tắt "Alexa", trạng thái và địa chỉ server |
| Không làm phiền | [im lặng ngay, tự bật mỗi đêm, giờ im lặng](#không-làm-phiền) |
| Màn hình | độ sáng, [cỡ chữ](#cỡ-chữ), cảnh nền (Vịnh biển, Ruộng bậc thang hoặc Thành phố), ứng dụng mở khi vuốt 2 ngón theo từng hướng |
| Màn chờ | thời gian chờ (30 giây, 1, 5, 10 phút hoặc không nghỉ), độ sáng ban ngày và ban đêm, ảnh màn chờ, slogan |
| Nơi ở và ngôn ngữ | nơi dùng cho thời tiết, [ngôn ngữ](#ngôn-ngữ), giờ, múi giờ |
| Thiết bị | phiên bản và cập nhật, Device ID, khởi động lại, xóa mọi cài đặt |

"Khởi động lại" và "Xóa mọi cài đặt" phải giữ đủ 3 giây. **Xóa thì mất** Wi-Fi, server, nơi ở, ghim, cử chỉ 2 ngón, lời nhắc, việc cần làm, báo thức, ngôn ngữ, cỡ chữ, cảnh nền, các mức đã chỉnh, mã PIN của trang web, ảnh bìa nhạc đã tải và mọi ảnh trong album.

### Ngôn ngữ

Panel có tiếng Việt (mặc định) và tiếng Anh. Chọn bằng nút **VI | EN** ở màn Xin chào lúc thiết lập, ở **Cài đặt → Nơi ở và ngôn ngữ**, hoặc ở phần Cài đặt của [trang web của panel](#trang-web-của-panel). Panel và trang web đổi cùng lúc và nhớ lựa chọn này. Bản tin sáng cũng được đọc bằng tiếng Anh, nên giọng đọc trên server phải nói được tiếng Anh. Nội dung tin tức, tên bài hát, lời nhắc đã đặt và câu trả lời của trợ lý không đổi theo.

### Cỡ chữ

Bốn mức **Nhỏ**, **Vừa** (mặc định), **Lớn** và **Rất lớn**, áp dụng cho mọi màn của panel. Chọn ở **Cài đặt → Màn hình**, hoặc ở phần Cài đặt của [trang web của panel](#trang-web-của-panel). Panel đổi ngay và nhớ lựa chọn này. Chữ vốn đã to như đồng hồ thì giữ nguyên; chỗ chật thì chữ chỉ to lên vừa khung. Cỡ chữ của trang web theo trình duyệt, không theo mức này.

### Trang web của panel

![Trang web trên máy tính](giao-dien/anh/e7-web-may-tinh.jpg)

Xem trạng thái và chỉnh ngôn ngữ, cỡ chữ và cảnh nền trên panel, âm lượng, độ sáng, màn chờ, "Alexa", tiếng ting, im lặng mỗi đêm và giờ im lặng từ điện thoại hoặc máy tính cùng mạng, không cần server.

1. Mở **Cài đặt → Mạng → Trang web của panel**.
2. Quét mã QR, hoặc gõ địa chỉ đang hiện vào trình duyệt.
3. Nhập mã PIN sáu số trên màn. Trình duyệt được nhớ 90 ngày.

Trên trang này còn làm được:

- **Nhạc:** "Mở nhạc" để tìm theo tên bài hoặc ca sĩ rồi bấm một kết quả, panel phát ngay và nối tiếp các bài hợp với nó. Đang có nhạc thì dừng, phát tiếp, đổi bài, kéo thanh ở đáy thẻ để tua.
- **Lời nhắc và báo thức:** "Thêm lời nhắc", chọn giờ, rồi chọn các thứ để lặp lại hoặc một ngày. Bỏ trống cả hai thì nhắc vào lần tới gần nhất. Giờ tính theo panel.
- **Việc cần làm:** gõ rồi bấm "Thêm"; bấm một việc để đánh dấu xong, bấm lại để làm lại; dấu X bấm hai lần để bỏ. Màn hình panel đổi theo ngay.
- **Hẹn giờ:** từ 1 đến 180 phút, tối đa ba cái cùng lúc, tạm dừng được.
- **Bỏ** lời nhắc hoặc hẹn giờ: bấm dấu X hai lần. Không hoàn tác được.
- **Nơi xem thời tiết:** bấm tên nơi dưới nhiệt độ rồi tìm.

Kéo xong là lưu ngay, panel đổi theo liền. Các cài đặt khác vẫn đổi trên panel. "Đổi mã" bắt mọi máy nhập lại; tắt "Cho mở trang web" thì không ai vào được. Địa chỉ có thể đổi khi router cấp IP khác. Trang không mã hóa, nên chỉ dùng trong mạng nhà.

### Album ảnh

1. Mở trang web của panel trên điện thoại hoặc máy tính, bấm **Thêm ảnh** rồi chọn một hoặc nhiều ảnh. Giữ trang mở tới khi báo "Đã tải xong".
2. Trên panel, mở **Ứng dụng → Album**. Vuốt ngang để đổi ảnh, chạm để ẩn hoặc hiện nút. Ảnh mới tải đứng đầu.

Ảnh được cắt vuông cho vừa màn, nên hãy giữ ảnh gốc ở nơi khác. Xóa ảnh thì bấm vào ảnh trên trang web, rồi bấm "Xóa khỏi panel" hai lần. Album chứa tối đa 1.000 ảnh. Ảnh HEIC của iPhone chỉ tải được nếu trình duyệt đọc được loại này; không thì đổi sang JPEG.

## Khi có trục trặc

| Hiện tượng | Thử |
| --- | --- |
| Gọi "Alexa" không thưa | Đang phát nhạc thì chạm nút micro. Thử đọc kiểu tiếng Anh. Vẫn không được thì xem "Gọi bằng" trong Cài đặt đã bật chưa |
| Mất Wi-Fi | **Cài đặt → Mạng**, chọn lại mạng |
| Không gọi được server | Xem server có đang chạy không, và địa chỉ ở **Cài đặt → Trợ lý** |
| Server chưa nhận thiết bị | Duyệt thiết bị trên trang quản trị theo Device ID ở **Cài đặt → Thiết bị** |
| Không có thời tiết | Chọn nơi ở và kiểm tra Internet |
| Giờ hiện `--:--` | Panel chưa lấy được giờ, kiểm tra mạng |
| Nhạc không tải được | Kiểm tra Internet, chạm thử lại |

Lỗi khác, xem log và cứu bo: [go-loi.md](go-loi.md).

## Chưa có

- Gọi "Alexa" khi đang phát nhạc, và ngắt lời bằng giọng nói. Đã có [thiết kế](am-thanh-song-cong.md).
- Kết nối mã hóa tới server: chỉ dùng trong mạng nhà tin cậy.
- Điều khiển relay và RS485: phần cứng có, firmware chưa dùng.

## Thử trên máy tính

Bản sim dùng dữ liệu mẫu, không cần server. Lệnh dưới mở panel và cho báo thức reo sau 3 giây:

```bash
scripts/build-sim.sh
VELA_DEMO=mua,viec4,baothuc ./build-sim/vela-panel
```

Các từ khác của `VELA_DEMO`: [phat-trien.md](phat-trien.md#chế-độ-demo).
