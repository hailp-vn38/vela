# Giao diện đã chốt

Mô tả giao diện của panel 720x720, theo firmware ngày 28/12/2026.

**Đã triển khai** mọi màn ở mục 2, mới kiểm trên bản sim. Phần chưa có dữ liệu thật thì chạy bằng [chế độ demo](phat-trien.md#chế-độ-demo). **Chưa đo trên bo.**

**Ảnh** trong [`giao-dien/anh/`](giao-dien/anh) chụp từ bản sim, đúng tỉ lệ 1:1 với màn hình. Đổi giao diện xong thì dựng bản sim rồi chụp lại, đừng sửa ảnh bằng tay:

```bash
docs/giao-dien/chup-sim.sh
```

- Thêm vài chữ đầu của tên ảnh để chỉ chụp một phần, ví dụ `chup-sim.sh g1`. Danh sách cảnh nằm ở cuối tệp đó.
- Tên bài hát, lời nhắc, nhiệt độ, tên mạng trong ảnh đều là dữ liệu mẫu. Ngày giờ cũng đặt sẵn, mặc định 22/12/2026.
- Ảnh chụp ở [chế độ demo](phat-trien.md#chế-độ-demo) có nút micro ở hầu hết các màn. Trên panel thật nút này chỉ hiện khi không nghe "Alexa".

**Mẫu HTML** là bản phác lúc thiết kế, mở bằng trình duyệt để thử. Mẫu không được sửa theo firmware nên có chỗ đã cũ: lệch nhau thì theo ảnh và firmware.

- Màn chính, nhạc, thoại: [`giao-dien/mau.html`](giao-dien/mau.html). Mỗi nút dưới màn hình thay cho một câu nói. Font icon tải từ mạng.
- Thiết lập ban đầu và màn chờ: [`giao-dien/thiet-lap-cho.html`](giao-dien/thiet-lap-cho.html), mở kèm `?m=<tên màn>`, ví dụ `?m=wifi`.
- Đến giờ nhắc và báo lỗi: [`giao-dien/nhac-loi.html`](giao-dien/nhac-loi.html), cũng mở kèm `?m=<tên màn>`, ví dụ `?m=nhac`.
- Ba màn vuốt ngang: [`giao-dien/ba-man.html`](giao-dien/ba-man.html), kéo thử được bằng chuột.
- Thêm, bỏ ghim: [`giao-dien/ghim.html`](giao-dien/ghim.html), chạm và giữ thử được bằng chuột.
- Cảnh nền Ruộng bậc thang: [`giao-dien/ruong-bac-thang.html`](giao-dien/ruong-bac-thang.html), kéo thử được bằng chuột.
- Cảnh nền Thành phố và ô kính: [`giao-dien/thanh-pho.html`](giao-dien/thanh-pho.html), kéo thử được bằng chuột.
- Các màn ngoài ba màn chính theo Ruộng bậc thang và Thành phố, 47 màn: [`giao-dien/man-theo-canh.html`](giao-dien/man-theo-canh.html), chọn cảnh và lúc trong ngày ở đầu trang.
- Màn thời tiết: [`giao-dien/thoi-tiet.html`](giao-dien/thoi-tiet.html), kéo thử được bằng chuột.
- Màn hẹn giờ: [`giao-dien/hen-gio.html`](giao-dien/hen-gio.html), kéo thử được bằng chuột.
- Màn lịch: [`giao-dien/lich.html`](giao-dien/lich.html), vuốt thử được bằng chuột.
- Màn lời nhắc: [`giao-dien/loi-nhac.html`](giao-dien/loi-nhac.html), chạm thử được bằng chuột.
- Màn việc cần làm: [`giao-dien/viec-can-lam.html`](giao-dien/viec-can-lam.html), chạm và kéo thử được bằng chuột.
- Khám phá và danh sách nhạc: [`giao-dien/kham-pha.html`](giao-dien/kham-pha.html), kéo và chạm thử được bằng chuột.
- Lời bài hát: [`giao-dien/loi-bai-hat.html`](giao-dien/loi-bai-hat.html), kéo và chạm thử được bằng chuột.
- Tin tức: [`giao-dien/tin-tuc.html`](giao-dien/tin-tuc.html), chạm và vuốt thử được bằng chuột.
- Loa Bluetooth: [`giao-dien/loa.html`](giao-dien/loa.html), kéo và chạm thử được bằng chuột.
- Chuyển màn: [`giao-dien/chuyen-man.html`](giao-dien/chuyen-man.html), chạm thử được bằng chuột.
- Cài đặt: [`giao-dien/cai-dat.html`](giao-dien/cai-dat.html). Vuốt xuống: [`giao-dien/vuot-xuong.html`](giao-dien/vuot-xuong.html).
- Ảnh nền nhúng vào firmware (`assets/nen/`) thì vẫn xuất từ mẫu, bằng `docs/giao-dien/chup.sh`.

## 1. Nguyên tắc

1. **Điều khiển bằng giọng nói.** Màn hình để nhìn. Ngoài màn ứng dụng, màn ghim, các màn thiết lập, màn nhắc, sóng báo lỗi, album và tin tức, chỉ chạm được: nút quay lại, ô nhạc, ô lời nhắc, ô hẹn giờ và ô việc cần làm (mở màn tương ứng), nút dừng ở ô nhạc, nhiệt độ (mở màn thời tiết), dòng ngày (mở màn lịch), màn thời tiết, màn hẹn giờ, màn lịch, màn lời nhắc, màn việc cần làm, các nút ở màn nhạc, tấm cài đặt nhanh, các ô trong Cài đặt, và nút micro khi panel không nghe "Alexa".
2. **Cả màn hình trả lời bằng hình.** Lời đáp đã có giọng đọc, chữ chỉ là phụ đề nhỏ.
3. **Orb chỉ hiện khi đang thoại**, nổi trên mọi màn, không nằm trong khung. Lúc rảnh không có Orb.
4. **Chỉ dùng màu phẳng.** Màn 18 bit sẽ lộ sọc nếu dùng dải chuyển màu.
5. **Không có dữ liệu thì ẩn**, không hiện ô trống. Trừ màn ghim: mục người dùng tự ghim luôn đứng đúng chỗ, chưa có dữ liệu thì ghi "Chưa phát", "Chưa có".

## 2. Các màn

### Màn chính

| Chiều mưa | Ngày nắng | Đêm |
| --- | --- | --- |
| ![](giao-dien/anh/01-chinh-chieu-mua.png) | ![](giao-dien/anh/02-chinh-ngay-nang.png) | ![](giao-dien/anh/03-chinh-dem.png) |

| Không có nhạc | Chỉ có nhạc | Không có gì |
| --- | --- | --- |
| ![](giao-dien/anh/04-chinh-khong-nhac.png) | ![](giao-dien/anh/05-chinh-chi-nhac.png) | ![](giao-dien/anh/06-chinh-trong.png) |

### Ba màn vuốt ngang

Màn chính ở giữa. Màn ghim ở bên trái, màn ứng dụng ở bên phải: vuốt sang phải mở màn ghim, vuốt sang trái mở màn ứng dụng. Ba màn là một cảnh trải ngang, đổi màu cùng nhau theo giờ và thời tiết; ba chấm ở đáy cho biết đang ở đâu.

| Ghim | Đang vuốt | Ứng dụng |
| --- | --- | --- |
| ![](giao-dien/anh/44-ghim.png) | ![](giao-dien/anh/46-dang-vuot.png) | ![](giao-dien/anh/43-ung-dung.png) |

**Cảnh nền:** chọn Vịnh biển (mặc định), Ruộng bậc thang hoặc Thành phố ở [Cài đặt](#cài-đặt) → Màn hình, hoặc trên trang web.

| Cảnh | Ghim | Màn chính | Ứng dụng |
| --- | --- | --- | --- |
| Ruộng bậc thang | ![](giao-dien/anh/47-canh-ruong-ghim.png) | ![](giao-dien/anh/47-canh-ruong.png) | ![](giao-dien/anh/47-canh-ruong-ung-dung.png) |
| Thành phố | ![](giao-dien/anh/47-canh-pho-ghim.png) | ![](giao-dien/anh/47-canh-pho.png) | ![](giao-dien/anh/47-canh-pho-ung-dung.png) |

- Cảnh nào cũng có bốn bản: nắng, mây hoặc mưa, chiều, đêm.
- Chỉ đổi nền ba màn chính, màu chữ trên nền, thềm giữa hai dãy nhà và phần trống của cột mức. Các màn khác vẫn là cảnh vịnh.
- Sửa mẫu Ruộng bậc thang xong thì chạy `docs/giao-dien/chup.sh nen/rbt` để xuất lại 12 ảnh. Màu cột mức, thềm và chữ thì chép tay vào `pano.c` và `scene.c`.
- Thành phố là ảnh dựng 3D trong `docs/giao-dien/thanh-pho-dung.html`. Sửa xong thì chạy `docs/giao-dien/thanh-pho-dung.sh` để xuất lại 12 ảnh JPEG và ảnh cho mẫu.
- Riêng Thành phố, các ô, cột mức và dãy nhà là kính mờ. `glass.c` làm mờ cảnh một lần khi đổi cảnh rồi vẽ sẵn từng tấm kính vào một ảnh, lúc vuốt chỉ chép ảnh. Lúc sửa ghim các ô vẫn là màu đặc.
- Thêm cảnh: thêm một dòng vào bảng `THEME` trong `scene.c`, nền hai màn bên trong `pano.c`, tên trong `system_groups.c` và trang web.

**Các màn khác** cũng theo cảnh đang chọn; ở Vịnh biển thì giữ màu riêng của từng màn. Máy mới hoặc vừa xóa mọi cài đặt luôn ở Vịnh biển, nên các bước thiết lập lần đầu thường hiện theo cảnh đó.

| | Cài đặt | Hẹn giờ | Lời nhắc | Nhạc |
|---|---|---|---|---|
| Ruộng bậc thang | ![](giao-dien/anh/47-ruong-cai-dat.png) | ![](giao-dien/anh/47-ruong-hen-gio.png) | ![](giao-dien/anh/47-ruong-loi-nhac.png) | ![](giao-dien/anh/47-ruong-nhac.png) |
| Thành phố | ![](giao-dien/anh/47-pho-cai-dat.png) | ![](giao-dien/anh/47-pho-hen-gio.png) | ![](giao-dien/anh/47-pho-loi-nhac.png) | ![](giao-dien/anh/47-pho-nhac.png) |

| | Báo thức | Bản tin sáng | Tìm nhạc | Chọn nơi |
|---|---|---|---|---|
| Ruộng bậc thang | ![](giao-dien/anh/47-ruong-bao-thuc.png) | ![](giao-dien/anh/47-ruong-ban-tin.png) | ![](giao-dien/anh/47-ruong-tim-nhac.png) | ![](giao-dien/anh/47-ruong-chon-noi.png) |
| Thành phố | ![](giao-dien/anh/47-pho-bao-thuc.png) | ![](giao-dien/anh/47-pho-ban-tin.png) | ![](giao-dien/anh/47-pho-tim-nhac.png) | ![](giao-dien/anh/47-pho-chon-noi.png) |

| | Xin chào | Đang kết nối | Địa chỉ server | Trang web của panel |
|---|---|---|---|---|
| Ruộng bậc thang | ![](giao-dien/anh/47-ruong-xin-chao.png) | ![](giao-dien/anh/47-ruong-dang-noi.png) | ![](giao-dien/anh/47-ruong-server.png) | ![](giao-dien/anh/47-ruong-trang-web.png) |
| Thành phố | ![](giao-dien/anh/47-pho-xin-chao.png) | ![](giao-dien/anh/47-pho-dang-noi.png) | ![](giao-dien/anh/47-pho-server.png) | ![](giao-dien/anh/47-pho-trang-web.png) |

| | Báo lỗi | Mất loa Bluetooth | Khung ảnh | Khung ảnh có slogan |
|---|---|---|---|---|
| Ruộng bậc thang | ![](giao-dien/anh/47-ruong-loi-wifi.png) | ![](giao-dien/anh/47-ruong-loi-loa.png) | ![](giao-dien/anh/47-ruong-khung-anh.png) | ![](giao-dien/anh/47-ruong-khung-anh-slogan.png) |
| Thành phố | ![](giao-dien/anh/47-pho-loi-wifi.png) | ![](giao-dien/anh/47-pho-loi-loa.png) | ![](giao-dien/anh/47-pho-khung-anh.png) | ![](giao-dien/anh/47-pho-khung-anh-slogan.png) |

- `land.c`: bảng màu bốn cảnh của Ruộng bậc thang (trời, tám bậc ruộng, nước, lúa chín) và các hình dùng chung: mặt trời, bờ ruộng, nhà sàn, cò, mưa. Mọi thứ vẽ thẳng, không giữ ảnh.
- `city.c`: ảnh thành phố của màn đang mở, phần có chữ thì làm mờ và tối sẵn một lần, nên ô kính chỉ là một lớp màu trong. Tốn 2 MB, thêm 2 MB ở màn có mặt nước (Hẹn giờ, Loa đang nối); rời màn thì trả lại. Màn chờ và lúc báo giữ thêm một ảnh 2 MB khi đang hiện.
- Cảnh được giữ yên trong lúc một màn đang mở (`scene_screen()`); trời đổi thì màn dựng lại ở lần màn chờ kế tiếp.
- Báo thức và bản tin sáng luôn là buổi sáng (`scene_morning()`: ngày, hoặc mưa nếu trời xấu). Báo thức sáng dần trong một phút, đi từ cảnh đêm qua cảnh chiều tới cảnh sáng; ở Thành phố là hai ảnh chồng lên nhau nên giữ 4 MB lúc đang sáng dần, sau đó 2 MB.
- `form.c`: nền, màu ô, nút, bàn phím cho các màn nhập chữ, chọn trong danh sách và báo một điều ngắn (thiết lập, Wi-Fi, server, slogan, tìm nhạc, chọn nơi, trang web). Cảnh đang kết nối nằm ở `stage_sail()` trong `stage.c`.
- Báo lỗi giữ màu đỏ ở mọi cảnh: Ruộng bậc thang là hai bờ ruộng đỏ, Thành phố là tấm đỏ tô đặc để lúc trượt lên không phải trộn với nền. Khung ảnh: ảnh vẫn choán cả màn, chỉ phần dưới đổi thành bậc ruộng hoặc ô kính tối, và đứng yên khi ảnh trượt.
- Từ 22 giờ đến 6 giờ, màn chờ và lúc báo vẫn nền đen ở mọi cảnh.
- Nhà sàn, cò và xe bay là ảnh nhỏ xuất từ `man-theo-canh.html`: `docs/giao-dien/chup.sh nen/rbt-nha`, `nen/rbt-co`, `nen/tp-xe`.

**Ứng dụng:** mỗi ứng dụng một nhà, tường ghi thông tin đang có.

- Thứ tự: Nhạc, Thời tiết, Lịch, Lời nhắc, Hẹn giờ, Tin tức, Album, Cần làm, Cài đặt. Cài đặt luôn đứng cuối.
- Tin tức chỉ có nhà khi đã có tin, Lịch khi panel đã biết giờ. Các nhà khác luôn có.
- Đủ chín nhà thì dãy sau năm nhà, tường 129 px, tên cỡ 24; dãy trước bốn nhà, tường 164 px. Chưa có tin tức thì còn tám nhà, mỗi dãy bốn ([ảnh](giao-dien/anh/e4-pho-tam-nha.png)).
- Nhà Cài đặt mở thẳng [Cài đặt](#cài-đặt). Màn chính không còn nút bánh răng; [cài đặt nhanh](#vuốt-xuống-mở-cài-đặt-nhanh) mở bằng cách vuốt xuống.

**Ghim:** lưới 4×4, ô 157×155.

- Hai cột kéo dọc để đổi mức; kéo ngang trên cột vẫn là vuốt màn.
- Chạm 5, 10, 15 hoặc 30 phút là đếm ngay. Đang đếm thì bốn ô gộp thành một, chạm để mở màn hẹn giờ.
- Ô trống có dấu cộng. Chạm vào thì mở trang chọn; mục được chọn nằm ngay chỗ vừa chạm, rồi về lưới ở trạng thái đang sửa.
- **Sửa:** giữ lâu 0,4 giây ở bất kỳ đâu thì mỗi ô hiện dấu trừ ngay tại chỗ. Trên hai cột phải giữ yên khoảng 0,8 giây, để ngập ngừng trước khi kéo không bị tính là giữ. Chạm một ô để bỏ; bỏ nhầm thì có "Hoàn tác". Chạm "Xong", chạm chỗ trống hoặc vuốt sang màn khác là thôi sửa.
- Trang chọn chỉ liệt kê mục chưa ghim. Mục không vừa chỗ thì xếp sau, mờ đi và ghi lý do, ví dụ "Cần 2 ô ngang".
- Bỏ một mục thì các ô khác đứng yên. Chưa kéo thả để đổi chỗ được: bỏ rồi thêm ở ô khác.
- Mặc định có âm lượng, độ sáng, hẹn nhanh, Alexa và nhạc, chừa một ô trống để thấy dấu cộng. Ghim thêm được: nghỉ màn, im lặng, thời tiết, lời nhắc, lịch, khám phá, cài đặt.
- Vị trí lưu ở khóa `pin_cells`. Panel đã chọn ghim từ bản trước thì giữ nguyên lựa chọn cũ (khóa `pins`), trừ ô Tin tức đã bỏ vì chưa có nguồn tin.

| Đang sửa | Vừa bỏ một mục | Chọn mục |
| --- | --- | --- |
| ![](giao-dien/anh/44-ghim-sua.png) | ![](giao-dien/anh/44-ghim-bo.png) | ![](giao-dien/anh/45-chon-ghim.png) |

Mở màn khác rồi quay về bằng nút quay lại thì vẫn ở màn vừa rời. Màn chờ bật lên thì đưa về màn chính.

**Về thẳng màn chính:** ở mọi màn khác, đặt ngón tay trong 32 px sát đáy rồi vuốt lên 80 px. Luôn về màn giữa, không dừng ở màn ghim hay màn ứng dụng.

- Vạch kem 120×5 ở giữa đáy, độ đục 45 %, là gợi ý.
- Chạm trong dải đó vẫn tới nút bên dưới, tính lúc nhả tay. Kéo bắt đầu từ dải đó thì không cuộn và không đổi mức của màn.
- Không có ở ba màn chính và lúc thiết lập ban đầu. Lớp thoại, lời nhắc, chuông, báo lỗi và màn chờ nằm trên nên cũng không nhận cú vuốt này.

### Vuốt xuống mở cài đặt nhanh

| Màn chính | Đang kéo | Đã mở | Trên màn nhạc |
| --- | --- | --- | --- |
| ![](giao-dien/anh/f1-1-man-chinh.png) | ![](giao-dien/anh/f1-2-dang-keo.png) | ![](giao-dien/anh/f1-3-da-mo.png) | ![](giao-dien/anh/f1-4-tren-nhac.png) |

- **Mở:** ở màn chính kéo xuống từ đâu cũng được. Ở màn khác, kể cả màn ghim và màn ứng dụng, phải bắt đầu trong 32 px sát mép trên, để không tranh với danh sách và cột mức. Vạch kem ở mép trên là gợi ý.
- Tấm đi theo ngón tay. Nhả tay khi đã qua một phần tư hoặc đang hất nhanh thì mở hẳn, chưa tới thì tự rút lên.
- **Đóng:** vuốt lên từ bất kỳ đâu, kể cả trên thanh mức, hoặc chạm phần còn hở bên dưới. Đổi màn, có lớp thoại, chuông, báo lỗi hay màn chờ thì tấm tự cất.
- Màn bên dưới vẫn giữ nguyên, đóng tấm lại là dùng tiếp.
- Không mở lúc thiết lập ban đầu và khi có lớp nổi đang che màn.
- Ngoài màn chính, chạm trong dải mép trên vẫn tới nút bên dưới, tính lúc nhả tay.
- **Vẽ:** lúc kéo thì hiện ảnh chụp sẵn của màn dưới và của tấm, mỗi khung chỉ chép điểm ảnh; tốn khoảng 4 MB tới khi dừng. Chưa đo trên bo.

**Vuốt 2 ngón** theo bốn hướng để mở ứng dụng, chọn ở [Cài đặt](#cài-đặt) → Màn hình. Mặc định cả bốn hướng đều trống.

- Cả hai ngón phải cùng đi 90 px về một phía. Chụm, xòe, vuốt chéo, một ngón đứng yên hoặc ba ngón thì không tính. Mỗi cú chỉ mở một lần, muốn vuốt tiếp phải nhấc hết tay.
- Ngón thứ hai chạm vào thì hủy thao tác một ngón đang dở.
- Màn chờ đang bật thì vuốt là thoát và mở luôn ứng dụng. Có lớp thoại, lời nhắc, chuông, báo lỗi, hoặc đang thiết lập ban đầu thì không mở.
- **Chưa thử trên bo:** cần xem driver GT911 có báo đủ hai ngón không. Thử trên sim: giữ Shift rồi kéo chuột.

### Chuyển màn

Màn mới nở thành đĩa tròn từ chỗ chạm trong 650 ms. Quay lại thì đĩa thu về đúng chỗ đó trong 500 ms.

- Quanh đĩa có hai vòng dày 90 px, lấy màu tường và mái của nhà ứng dụng tương ứng. Cài đặt dùng màu xanh nước. Màn không có màu riêng thì dùng màu tím.
- Chỉ chạy khi mở bằng cách chạm. Mở bằng giọng nói hoặc màn tự chuyển thì đổi thẳng.
- Trong lúc chuyển thì không nhận chạm. Có lệnh đổi màn khác thì bỏ hiệu ứng, sang luôn màn đó.
- Vuốt giữa ba màn chính không dùng hiệu ứng này.

### Thời tiết

| Trước khi mưa | Đang mưa | Đêm |
| --- | --- | --- |
| ![](giao-dien/anh/48-thoi-tiet-sap-mua.png) | ![](giao-dien/anh/53-thoi-tiet-dang-mua.png) | ![](giao-dien/anh/49-thoi-tiet-dem.png) |

| Kéo tới 18:00 | Chọn nơi | Chưa lấy được |
| --- | --- | --- |
| ![](giao-dien/anh/50-thoi-tiet-keo-gio.png) | ![](giao-dien/anh/51-chon-noi.png) | ![](giao-dien/anh/52-thoi-tiet-chua-co.png) |

- Dãy đồi là đường nhiệt độ 24 giờ tới, mép trái là bây giờ. Vệt mưa nằm đúng giờ có mưa, càng dày càng chắc mưa.
- Kéo ngang trên đồi: mặt trời đi theo ngón tay, số và màu trời đổi theo giờ đó. Thả tay thì về hiện tại.
- Mặt nước là bảy ngày, số trên cao nhất, số dưới thấp nhất.
- Mở từ nhà "Thời tiết", ô ghim, hoặc chạm nhiệt độ ở màn chính. Chưa chọn nơi thì vào thẳng trang chọn nơi.
- Đổi nơi: chạm bánh răng hoặc tên nơi ở màn thời tiết, hoặc nhóm "Nơi ở và ngôn ngữ" trong Cài đặt. Chọn xong thì về màn vừa mở. "Nơi khác" mở bàn phím và tìm bằng geocoding của Open-Meteo, gõ không dấu được, hiện tối đa năm nơi.
- Mất mạng quá một giờ thì ghi giờ lấy cạnh tên nơi, quá 24 giờ thì bỏ số cũ. Chưa lấy được lần nào thì hiện màn báo.

**Nguồn: Open-Meteo.** Không cần khóa, gọi được bằng HTTP thường nên không thêm TLS. Một lần gọi có số từng giờ và theo ngày cho tám ngày; "hiện tại" là số của giờ này. Lấy lại mỗi 30 phút, hỏng thì thử lại sau 30 giây. Đã gọi thử ngày 22/12/2026.

- Chỉ coi là mưa khi mã thời tiết là mưa **và** xác suất từ 30 %. Mã của ngày lấy theo giờ xấu nhất: hôm thử, Hà Nội báo mưa phùn trong khi xác suất cao nhất chỉ 10 %.
- Tạnh 1–2 giờ giữa hai lần mưa thì vẫn tính là một đợt.
- Gói miễn phí chỉ cho dùng phi thương mại, dưới 10.000 lần gọi mỗi ngày, và phải ghi nguồn (CC BY 4.0). Trang chọn nơi có dòng ghi nguồn.
- Tọa độ của nơi đã chọn được gửi tới Open-Meteo, không mã hóa.

### Hẹn giờ

Mặt nước là thời gian còn lại; con thuyền của màn chính nổi trên đó và hạ dần tới đáy.

| Đặt giờ | Đặt trên một giờ | Đang đếm |
| --- | --- | --- |
| ![](giao-dien/anh/54-dat-gio.png) | ![](giao-dien/anh/55-dat-gio-lau.png) | ![](giao-dien/anh/56-dang-dem.png) |

| Phút cuối | Tạm dừng | Còn trên một giờ |
| --- | --- | --- |
| ![](giao-dien/anh/57-phut-cuoi.png) | ![](giao-dien/anh/58-tam-dung.png) | ![](giao-dien/anh/61-tren-mot-gio.png) |

| Hai hẹn giờ | Ba hẹn giờ |
| --- | --- |
| ![](giao-dien/anh/59-hai-hen-gio.png) | ![](giao-dien/anh/60-ba-hen-gio.png) |

- Kéo dọc ở bất kỳ đâu trên trời hoặc nước để đặt giờ, từ 1 phút đến 3 giờ. Dưới 15 phút nhảy từng phút, dưới 1 giờ nhảy 5 phút, trên nữa nhảy 15 phút.
- Thước có bảy khoảng cao bằng nhau (66 px): 0, 5, 10, 15, 30 phút, 1, 2, 3 giờ. 0 phút ở y = 584. Đang đếm vẫn dùng thước này, nên kéo được để thêm bớt.
- Chưa có hẹn giờ nào thì mở vào trang đặt, sẵn 10 phút. Có một thì mở thẳng cái đó, có từ hai thì mở trang xem chung.
- Tối đa ba hẹn giờ. Trang chung dùng chung thước: nước thấp nhất là sắp reo nhất. Chạm một cột để mở riêng.
- Hẹn giờ đặt bằng tay tên là "Hẹn giờ"; tên riêng chỉ có khi đặt bằng giọng nói.
- Hết giờ thì hiện màn [hết giờ hẹn](giao-dien/anh/35-het-gio.png). Số phút ở đó là tổng, tính cả phần đã thêm bớt.
- Mở từ nhà "Hẹn giờ", ô hẹn giờ ở màn chính, hoặc ô đang đếm ở màn ghim.
- Màn chính, màn ghim, nhà "Hẹn giờ" và màn chờ hiện cái sắp reo nhất; màn chính và màn ghim ghi thêm "+1", "+2" nếu còn cái khác. Cái đang dừng chỉ hiện khi không còn cái nào chạy, và không hiện ở màn chờ.
- Đếm theo đồng hồ chạy đều, NTP chỉnh giờ không làm lệch. Khởi động lại panel thì mất hẹn giờ.

### Lịch

Nửa trên là ban ngày, ghi dương lịch. Nửa dưới là ban đêm, ghi âm lịch.

| Hôm nay | Ngày lễ | Ban đêm |
| --- | --- | --- |
| ![](giao-dien/anh/70-lich-hom-nay.png) | ![](giao-dien/anh/72-lich-tet.png) | ![](giao-dien/anh/74-lich-dem.png) |

| Cả tháng | Tháng có Tết | Tháng sáu tuần |
| --- | --- | --- |
| ![](giao-dien/anh/75-lich-thang.png) | ![](giao-dien/anh/76-lich-thang-tet.png) | ![](giao-dien/anh/77-lich-thang-sau-tuan.png) |

- Mở ra là tờ ngày hôm nay. Vuốt ngang để đổi ngày, nút "Hôm nay" để quay lại, biểu tượng lịch để xem cả tháng.
- Chủ nhật và ngày lễ được nghỉ thì tờ lịch màu đỏ. Từ 19 giờ đến 6 giờ dùng màu tối.
- Mặt trăng vẽ theo ngày âm: đầu tháng sáng từ mép phải, sau rằm khuyết dần từ mép phải.
- Dòng cuối: ngày lễ của chính ngày đó (màu vàng). Không có thì điều sắp tới trong 3 ngày, rồi số ngày còn lại đến Tết nếu không quá 100, rồi ngày gần nhất.
- Cả tháng: đĩa cam là hôm nay, đĩa đỏ là lễ được nghỉ, đĩa trăng là rằm, vòng tròn là mùng một, chấm là lễ không được nghỉ. Một ngày trùng nhiều thứ thì theo thứ tự đó. Chạm một ngày để mở tờ ngày.
- Mở từ dòng ngày ở màn chính hoặc nhà "Lịch". Dòng ngày ở màn chính có thêm ngày âm, ví dụ "14/11 âm".
- Âm lịch tính tại chỗ theo múi giờ 7, đúng trong khoảng 1901–2099, không cần mạng. Danh sách ngày lễ nằm ở `lunar.c`; đỏ là ngày lễ chính, không gồm nghỉ bù và các ngày nghỉ thêm được công bố từng năm.

### Lời nhắc

Mỗi việc là một dải màu tràn viền. Việc gần nhất cao nhất, hiện chữ lớn và thời gian còn lại; chuông mọc dần trong giờ cuối.

| Thường | Sắp đến giờ | Đang mở | Vừa bỏ |
| --- | --- | --- | --- |
| ![](giao-dien/anh/62-loi-nhac.png) | ![](giao-dien/anh/63-loi-nhac-sap-den.png) | ![](giao-dien/anh/64-loi-nhac-mo.png) | ![](giao-dien/anh/65-loi-nhac-vua-bo.png) |

| Một việc dài | Nhiều việc | Đêm | Trống |
| --- | --- | --- | --- |
| ![](giao-dien/anh/66-loi-nhac-mot-viec.png) | ![](giao-dien/anh/67-loi-nhac-nhieu.png) | ![](giao-dien/anh/68-loi-nhac-dem.png) | ![](giao-dien/anh/69-loi-nhac-trong.png) |

- **Màu theo giờ nhắc:** trước 5h chàm, 5–10h `#ffe9a8`, 10–15h `#8fd3ff`, 15–19h `#ffc15a`, 19–22h `#b73d63`, từ 22h `#30286b`. Hai dải liền nhau cùng buổi thì dải sau đậm hơn một nấc.
- **Chiều cao:** hai, ba việc thì dải sau cao 140; bốn việc 116; từ năm việc dải đầu 372, các dải sau 104 và kéo dọc được. Phần đầu màn 96 px đứng yên, lấy màu dải nằm sau nó.
- **Mở một dải:** dải đầu mở cao 496, dải khác 300, còn dải đầu co lại 196. Chuyển động 220 ms.
- **"Lùi 15 phút"** bấm được nhiều lần; lùi quá việc sau thì đổi chỗ. **"Bỏ nhắc"** để lại dải xám với nút "Hoàn tác" trong 5 giây; rời màn là bỏ hẳn.
- **Lời nhắc lặp lại** ghi kiểu lặp ("hằng ngày", "T2 đến T6", "T2 T5") cạnh thời gian còn lại, ở dải nhỏ thì thay cho ngày. Mở ra có ba nút: "Lùi 15 phút" (chỉ lần tới), "Bỏ lần này" (sang lần sau, không hoàn tác) và "Bỏ hẳn" (hoàn tác được).
- **Thời gian còn lại** chỉ ghi khi dưới 10 giờ.
- **Ban đêm** từ 22h đến 6h: nền đen, chữ mang màu của buổi.
- Không có nút thêm: đặt lời nhắc bằng giọng nói.

### Việc cần làm

Đã chạy trên bản sim, chưa thử trên bo. Dành cho việc tự làm, không có giờ và không reo chuông. Việc cần đúng giờ thì dùng Lời nhắc.

| Thường | Vừa xong | Ít việc | Một việc dài |
| --- | --- | --- | --- |
| ![](giao-dien/anh/g1-viec-can-lam.png) | ![](giao-dien/anh/g2-viec-vua-xong.png) | ![](giao-dien/anh/g3-viec-it.png) | ![](giao-dien/anh/g4-viec-mot-dai.png) |

| Nhiều việc | Xem việc đã xong | Xong hết | Trống | Đêm |
| --- | --- | --- | --- | --- |
| ![](giao-dien/anh/g5-viec-nhieu.png) | ![](giao-dien/anh/g6-viec-da-xong.png) | ![](giao-dien/anh/g7-viec-xong-het.png) | ![](giao-dien/anh/g8-viec-trong.png) | ![](giao-dien/anh/g9-viec-dem.png) |

- **Màu:** việc còn lại nền hồng `#ffa3bd`, đậm dần xuống dưới tới `#ee6a93`. Việc đã xong nền xanh `#7ee0b8`, xen `#3fb487`.
- **Thứ tự:** việc thêm trước đứng trên. Thêm việc mới thì cuộn tới việc đó.
- **Chiều cao:** tới ba việc thì chia đều màn, chữ 38–112 tùy độ dài. Từ bốn việc, mỗi dòng cao ít nhất 112, chữ 38, tối đa ba hàng chữ; không đủ chỗ thì kéo dọc.
- **Đánh dấu xong:** chạm bất kỳ đâu trên dòng. Màu xanh loang từ ô tròn ra kín dòng, kèm nút "Hoàn tác" trong 5 giây, rồi việc rơi xuống chồng ở đáy. Rời màn trong lúc đó vẫn tính là xong.
- **Chồng "Đã xong":** mỗi việc dày thêm một lớp 10 px, tối đa bảy lớp. Chạm để xem lại; chạm một việc trong đó là "Làm lại", việc về cuối danh sách. Sang ngày mới thì chồng tự dọn, việc chưa xong vẫn còn.
- **Ban đêm** từ 22h đến 6h: nền đen, chữ hồng, chồng đã xong chữ xanh.
- Không có nút thêm hay xóa trên màn: thêm và bỏ việc bằng giọng nói hoặc trang web của panel. Tối đa 32 việc, tính cả việc đã xong; đầy thì việc xong lâu nhất nhường chỗ.

**Ở trang web của panel** ([điện thoại](giao-dien/anh/g16-web-viec-dien-thoai.jpg), [máy tính](giao-dien/anh/g17-web-viec-may-tinh.jpg)): một khối hồng dưới các thẻ đang diễn ra. Ô nhập ở trên cùng, rồi việc chưa xong, rồi việc đã xong nền xanh.

- Cùng một danh sách với màn hình, lưu trên panel. Đổi ở web thì panel đổi ngay; đổi ở panel hay bằng giọng nói thì web hiện sau tối đa 3 giây.
- Bấm một dòng để đánh dấu xong, bấm lại để làm lại. Dấu X phải bấm hai lần mới bỏ.
- Việc vừa chạm xong trên panel, còn nút "Hoàn tác", thì web đã ghi là xong; bỏ dấu ở web cũng là hoàn tác.

**Ở màn chính:** ô hồng trong [khu ô](#khu-ô-ở-màn-chính), chỉ có khi còn việc.

| Chỉ có việc | Cùng nhạc | Cùng lời nhắc |
| --- | --- | --- |
| ![](giao-dien/anh/g10-chinh-viec.png) | ![](giao-dien/anh/g11-chinh-viec-nhac.png) | ![](giao-dien/anh/g12-chinh-viec-loi-nhac.png) |

| Cùng lời nhắc và hẹn giờ | Cùng nhạc và lời nhắc | Đủ bốn ô |
| --- | --- | --- |
| ![](giao-dien/anh/g13-chinh-viec-hai-o.png) | ![](giao-dien/anh/g14-chinh-viec-nhac-nhac.png) | ![](giao-dien/anh/g15-chinh-viec-du.png) |

- **Không có nhạc:** đứng vào chỗ của nhạc, 394×272, hoặc 672×272 nếu không có ô nào khác. Ghi "Còn 4 việc" và ba việc đầu.
- **Có nhạc:** xuống cột phải, dưới cùng. Một mình thì cao 272, vẫn đủ ba việc; có thêm ô khác thì chỉ ghi số việc và việc đầu tiên. Đủ ba ô thì mỗi ô cao 81, số cỡ 34, chữ cỡ 20.
- Chạm ô thì mở màn Việc cần làm. Không đánh dấu xong ngay ở màn chính, để khỏi chạm nhầm.

### Màn nhạc, và khi tắt "Alexa"

| Nhạc | Tắt từ đánh thức: micro hiện ở góc phải |
| --- | --- |
| ![](giao-dien/anh/08-nhac.png) | ![](giao-dien/anh/07-chinh-tat-alexa.png) |

Đầu màn nhạc có nút quay lại và kính lúp để tìm bài. Đang phát theo danh sách thì góc phải là nút mở danh sách, micro đứng ở x = 184; không có danh sách thì micro về góc phải, x = 624.

### Khám phá và danh sách nhạc

Dữ liệu lấy từ YouTube Music, tải sẵn từ lúc panel khởi động. Các ảnh dưới chụp ở [chế độ demo](phat-trien.md#chế-độ-demo) nên tên bài và bìa là mẫu. Mẫu bấm thử: [`giao-dien/kham-pha.html`](giao-dien/kham-pha.html).

| Khám phá | Thịnh hành | Nghệ sĩ |
| --- | --- | --- |
| ![](giao-dien/anh/90-kham-pha.png) | ![](giao-dien/anh/91-kham-pha-thinh-hanh.png) | ![](giao-dien/anh/92-kham-pha-nghe-si.png) |

| Danh sách | Đã cuộn | Danh sách của nghệ sĩ |
| --- | --- | --- |
| ![](giao-dien/anh/95-danh-sach.png) | ![](giao-dien/anh/96-danh-sach-cuon.png) | ![](giao-dien/anh/97-danh-sach-nghe-si.png) |

| Đang kéo | Không có nhạc đang phát | Không tải được |
| --- | --- | --- |
| ![](giao-dien/anh/93-kham-pha-dang-keo.png) | ![](giao-dien/anh/94-kham-pha-khong-nhac.png) | ![](giao-dien/anh/99-kham-pha-loi.png) |

- **Khám phá** là kệ đĩa kéo ngang. Đĩa than trượt ra khỏi bìa đang chọn, nền đổi sang màu của bìa đó.
- Chạm bìa để mở danh sách; ở Thịnh hành thì phát luôn bài đó. Nút tròn phát ngay mà không cần mở.
- Bốn nhóm: Gợi ý, Thịnh hành, Nghệ sĩ, Đã nghe. Nhóm nào trống thì ẩn. Panel chưa ghi lại bài đã nghe, nên Đã nghe chỉ hiện ở demo.
- Chưa tải xong thì hiện hai bìa trống. Tải hỏng thì có nút thử lại, và panel tự thử lại mỗi 30 giây. Quá 6 giờ thì tải bản mới khi không ở màn này.
- Nút làm mới ở x = 532 tải lại các nhóm; micro ở x = 440. Biểu tượng quay trong lúc tải, các bìa cũ vẫn dùng được. Có bản mới thì kệ về bìa đầu; hỏng thì dòng phụ báo "Chưa làm mới được, kiểm tra Wi-Fi".
- Mở bằng nhà Nhạc ở màn ứng dụng, hoặc `VELA_OPEN=music-explore`. Nút kính lúp mở màn tìm bài.
- Gợi ý dùng ảnh bìa thật, nền lấy màu từ ảnh. Nghệ sĩ là đĩa có ảnh ở giữa. Bìa ở Thịnh hành là số thứ hạng. Bảy bìa vẽ sẵn (`assets/nen/bia-*.png`) chỉ dùng ở demo.
- **Danh sách:** chạm một bài để phát. Bài đang phát có nền sáng. Cuộn thì phần đầu thu lại còn tên.
- Thanh đang phát cao 84 ở đáy hai màn, chạm để mở màn nhạc; không có nhạc thì ẩn.
- Phát từ một danh sách thì [màn nhạc](giao-dien/anh/98-nhac-co-danh-sach.png) có thêm nút để xem danh sách đó. Bài phát từ ô tìm kiếm, giọng nói, hoặc bài nối thêm sau khi hết danh sách thì không có nút này.

### Lời bài hát

Chạy với nhạc thật; các ảnh dưới chụp ở chế độ demo nên lời là mẫu tự viết. Mẫu bấm thử: [`giao-dien/loi-bai-hat.html`](giao-dien/loi-bai-hat.html).

| Đang hát | Câu dài | Dạo nhạc |
| --- | --- | --- |
| ![](giao-dien/anh/a1-loi.png) | ![](giao-dien/anh/a2-loi-cau-dai.png) | ![](giao-dien/anh/a3-loi-dao-nhac.png) |

| Đang kéo xem | Bài không có mốc thời gian | Nút Lời ở màn nhạc |
| --- | --- | --- |
| ![](giao-dien/anh/a4-loi-dang-keo.png) | ![](giao-dien/anh/a5-loi-khong-moc.png) | ![](giao-dien/anh/c1-nut-loa.png) |

- Thử trên sim: `VELA_DEMO=mua,nhac VELA_OPEN=music-lyrics`. Bài đầu có mốc, bấm bài kế là bài không có mốc, bấm lần nữa là bài không có lời.
- Mở bằng nút Lời hoặc chạm đĩa ở màn nhạc. Chạm đĩa nhỏ hoặc nút quay lại để về. Bài không có lời thì không có nút.
- Mốc thời gian có hay không tùy bài. **Có mốc:** câu đang hát đứng yên một chỗ, màu nhấn của bài phủ dần theo lời; đoạn dạo nhạc là ba chấm sáng dần. **Không có mốc:** mọi câu sáng như nhau và tự cuộn chậm theo thời gian bài, không tô câu nào.
- Kéo dọc để xem trước, 4 giây sau tự về câu đang hát; nút "Đang hát" để về ngay. Bài có mốc thì chạm một câu để hát từ câu đó.
- Con thuyền là vị trí trong bài, kéo để tua.
- Đang mở lời và đang phát thì không vào màn chờ. Tạm dừng thì vẫn nghỉ như thường.
- Đang mở lời mà chuyển sang bài không có lời thì hiện "Bài này không có lời".
- Lời lấy qua `lyrics_now()`: [LRCLIB hoặc YouTube Music](kien-truc.md#nhạc), ở demo là lời mẫu. Đang tải thì hiện "Đang tìm lời". Tối đa 200 câu, 400 dòng.

### Loa Bluetooth

**Giao diện đã dựng, chỉ chạy ở [chế độ demo](phat-trien.md#chế-độ-demo).** Panel chưa nối được loa thật, nên ngoài demo thì nút loa và ô loa đều ẩn. Mẫu bấm thử: [`giao-dien/loa.html`](giao-dien/loa.html). Tên loa là dữ liệu mẫu.

| Nút loa ở màn nhạc | Đang tìm | Chọn loa |
| --- | --- | --- |
| ![](giao-dien/anh/c1-nut-loa.png) | ![](giao-dien/anh/c2-dang-tim-loa.png) | ![](giao-dien/anh/c3-thay-loa.png) |

| Danh sách đủ | Đang nối | Đã nối |
| --- | --- | --- |
| ![](giao-dien/anh/c4-danh-sach-loa.png) | ![](giao-dien/anh/c5-dang-noi-loa.png) | ![](giao-dien/anh/c6-da-noi-loa.png) |

| Màn nhạc khi đã nối | Nối hỏng | Không thấy loa |
| --- | --- | --- |
| ![](giao-dien/anh/c7-nhac-ra-loa.png) | ![](giao-dien/anh/c8-noi-loa-hong.png) | ![](giao-dien/anh/c9-khong-thay-loa.png) |

| Chọn nơi phát, mở từ màn nhạc | Mất loa giữa bài | Lối vào từ Cài đặt |
| --- | --- | --- |
| ![](giao-dien/anh/c12-chon-noi-phat.png) | ![](giao-dien/anh/c10-mat-loa.png) | ![](giao-dien/anh/c11-cai-dat-loa.png) |

- Thử trên sim: `VELA_DEMO=nhac VELA_OPEN=speaker`. "Loa bếp" cố ý nối hỏng lần đầu. Thay `nhac` bằng `nhac,loa` (đã nối sẵn), `nhac,loamat` (mất loa sau 3 giây) hoặc `nhac,loakhong` (không thấy loa nào).
- **Nút loa ở màn nhạc chỉ để chọn nơi phát**: loa panel hoặc một loa đã từng nối. Chọn xong bảng đóng ngay, nút ghi "Đang nối" rồi tới tên loa. Chạm loa đang dùng để chỉnh âm lượng hoặc quên loa.
- Tìm loa mới: dòng "Thêm loa Bluetooth" cuối bảng, hoặc ô loa ở nhóm Âm thanh trong Cài đặt.
- Cái đĩa ở đáy là panel. Loa sóng mạnh nằm vòng trong, sóng yếu nằm vòng ngoài; trái hay phải không có nghĩa gì. Vàng là loa đã từng nối, xanh là loa mới.
- Hình chỉ chứa năm loa sóng mạnh nhất, còn lại mở bằng nút "+3 loa". Chỉ hiện thiết bị tự khai là loa hoặc tai nghe.
- Lúc tìm, ba vòng sáng lần lượt, mỗi 450 ms đổi một vòng, không vẽ liên tục.
- Đã nối: mặt nước là âm lượng của loa, kéo lên xuống để chỉnh, tách với âm lượng panel.
- **Chỉ nhạc ra loa Bluetooth.** Giọng trợ lý, chuông và báo thức vẫn ở loa panel.
- Mất loa thì nhạc tạm dừng rồi hỏi, không tự phát to ở panel. Chọn "Phát ở panel" hoặc nối lại được thì nhạc chạy tiếp.
- Sóng báo nối hỏng và mất loa nằm dưới lớp thoại và lời nhắc, tự đóng sau 60 giây. Chạm ngoài nút cũng đóng.
- Trạng thái lấy qua `speakers.h`. Khi có trình Bluetooth thật thì thay phần thân `speakers.c`.

Phần kỹ thuật phải thử trên bo trước khi nối loa thật:

- Loa thường nhận nhạc qua Bluetooth Classic (A2DP), không phải BLE. Giao diện vì vậy ghi "Bluetooth".
- Chưa biết ảnh hệ thống của bo có sẵn BlueZ và bluez-alsa hay phải build thêm.
- Wi-Fi của bo chỉ có băng 2,4 GHz, chung băng với Bluetooth: nhạc vừa tải vừa phát có thể giật.
- [Khử vọng](am-thanh-song-cong.md) lấy tham chiếu từ loa panel, nên không khử được tiếng loa Bluetooth. Gọi "Alexa" lúc loa đó đang phát có thể khó hơn.

### Tin tức

Đã có trong firmware, trong `src/ui/news/news_screen.c` và `news_page.c`. Mẫu bấm thử: [`giao-dien/tin-tuc.html`](giao-dien/tin-tuc.html). Tin, tên báo và hình trong ảnh là mẫu tự đặt; bản thật dùng ảnh của bài báo.

| Chồng báo | Một tin | Đang đọc |
| --- | --- | --- |
| ![](giao-dien/anh/d1-chong-bao.png) | ![](giao-dien/anh/d2-mot-tin.png) | ![](giao-dien/anh/d6-dang-nghe.png) |

| Tiêu đề dài | Tin không có ảnh | Đang vuốt |
| --- | --- | --- |
| ![](giao-dien/anh/d3-tieu-de-dai.png) | ![](giao-dien/anh/d4-khong-anh.png) | ![](giao-dien/anh/d5-dang-vuot.png) |

| Chồng báo, đêm | Một tin, đêm |
| --- | --- |
| ![](giao-dien/anh/d7-tin-dem.png) | ![](giao-dien/anh/d8-mot-tin-dem.png) |

| Đang lấy | Chưa lấy được | Tin cũ |
| --- | --- | --- |
| ![](giao-dien/anh/d10-dang-lay-tin.png) | ![](giao-dien/anh/d11-chua-lay-duoc.png) | ![](giao-dien/anh/d12-tin-cu.png) |

- **Chồng báo:** mỗi chủ đề một tờ, một màu, ghi tin mới nhất. Chủ đề có tin mới nhất nằm trên, kèm ảnh. Từ năm chủ đề thì kéo dọc.
- **Màu** theo thứ tự chủ đề trên server: `#8fd3ff`, `#7fe0b8`, `#b73d63`, `#ffc15a`, `#a78bff`, `#ff8d5c`, rồi lặp lại. Từ 22h đến 6h dùng màu tối cùng tông, ảnh giảm còn nửa độ sáng.
- **Một tin:** tối đa tám tin mỗi chủ đề. Vuốt ngang để đổi tin. Góc giấy gấp cũng sang tin sau; ở tin cuối, góc mang màu của chủ đề kế tiếp và mở chủ đề đó.
- **Chữ:** tiêu đề cỡ 40, tối đa bốn dòng; không có ảnh thì cỡ 56 hoặc 42. Tóm tắt lấp phần còn lại, thừa thì cắt.
- **Ảnh:** 720×316, phần cắt bỏ lấy 20 % ở trên và 80 % ở dưới để không mất đầu người. Ảnh hẹp hơn 480 px thì dùng bố cục không ảnh.
- **Nghe:** ở chồng báo thì đọc hai tin mới nhất của mỗi chủ đề; ở một tin thì đọc từ tin đó tới hết chủ đề. Màn tự lật theo tin đang đọc. Nền chuyển sang màu tối để Orb nổi lên, tóm tắt ẩn đi vì đã có giọng đọc.
- **Nhà ở màn ứng dụng** ghi "12 tin mới": số tin đang có trên panel mà server lấy về sau lần cuối mở màn này. Mở rồi thì ghi "Lấy lúc 19:00".
- **Không có toàn văn.** Chữ dài khó đọc trên tường, và bài tiếng Anh vẫn phải chờ dịch khi mở. Chọn nguồn và chủ đề vẫn làm ở trang quản trị.

#### Khảo sát dữ liệu ngày 23/12/2026

Database tin trên máy phát triển: 601 tin, 14 nguồn, bốn chủ đề, khoảng 120 tin mới mỗi ngày. Server lấy tin lúc 7:00 và 19:00.

| Số đo | Kết quả | Ảnh hưởng tới giao diện |
| --- | --- | --- |
| Độ dài tiêu đề | nửa số tin dưới 63 ký tự, 90 % dưới 94, dài nhất 200 | bốn dòng cỡ 40 đủ cho phần lớn |
| Tin không có ảnh | 75 trên 601 | cần bố cục không ảnh |
| Cỡ ảnh | phần lớn 720–1200 px; BBC 240, Guardian 140 | hai nguồn này dùng bố cục không ảnh |
| Loại ảnh | JPEG, PNG, WebP; có tệp 7 MB | server phải thu nhỏ trước khi gửi |

Vì vậy server chọn tin và thu nhỏ ảnh sẵn cho panel ([ADR 0199](../../../docs/adr/0199-news-and-web-collection.md)):

- Tin xếp theo thời điểm đăng thật, thiếu thì dùng lúc server lấy về. Các nguồn lần lượt, nên một nguồn đăng nhiều không chiếm hết tám tin.
- Tóm tắt là đoạn RSS nếu đã đúng tiếng Việt, không thì đoạn mở đầu của bản tóm tắt, tối đa 320 ký tự. Bài chưa có thì panel ẩn tóm tắt.

### Cài đặt

| Màn tổng | Mạng | Âm thanh |
| --- | --- | --- |
| ![](giao-dien/anh/80-cai-dat.png) | ![](giao-dien/anh/81-cai-dat-mang.png) | ![](giao-dien/anh/82-cai-dat-am-thanh.png) |

| Trợ lý | Không làm phiền | Màn hình |
| --- | --- | --- |
| ![](giao-dien/anh/83-cai-dat-tro-ly.png) | ![](giao-dien/anh/84-cai-dat-khong-lam-phien.png) | ![](giao-dien/anh/85-cai-dat-man-hinh.png) |

| Màn chờ | Nơi ở và ngôn ngữ | Thiết bị |
| --- | --- | --- |
| ![](giao-dien/anh/86-cai-dat-man-cho.png) | ![](giao-dien/anh/87-cai-dat-noi-o.png) | ![](giao-dien/anh/88-cai-dat-thiet-bi.png) |

| Chọn cảnh nền | Vuốt 2 ngón | Chọn ứng dụng cho một hướng |
| --- | --- | --- |
| ![](giao-dien/anh/89-canh-nen.png) | ![](giao-dien/anh/89-vuot-hai-ngon.png) | ![](giao-dien/anh/89-chon-ung-dung.png) |

- **Màn tổng:** tám nhóm là tám tầng nước cao 76, càng sâu càng tối, bên phải ghi trạng thái chính. Chạm thì nhóm mở ra cả màn, cùng màu nước với tầng của nó.
- **Chuyển động:** vào một nhóm hay sâu hơn thì phần nước trượt từ phải sang trong 280 ms, quay lại thì trượt ngược. Trời, thuyền và nút đầu màn đứng yên, tên màn hiện dần. Lúc trượt chỉ chép hai ảnh chụp sẵn; chưa đo trên bo.
- **Ba loại ô:** có mũi tên thì mở màn khác, có công tắc thì bật tắt (đang bật thì ô màu kem), có phần tô thì kéo. Thêm mục mới thì dùng `link_row()`, `switch_row()`, `level_row()` trong `system_groups.c`. Hàng cao 124, cách nhau 136, hàng đầu ở y = 140; một nhóm chứa được bốn hàng.
- Nút quay lại đi từng bước: chọn ứng dụng, bốn hướng vuốt, nhóm, màn tổng, rồi màn trước. Từ màn Wi-Fi, Server hay chọn nơi quay về thì nhóm vừa rời vẫn mở.
- Panel không có Bluetooth thì nhóm Âm thanh không có ô loa.
- Trạng thái server là kết quả của lần nối gần nhất, màn này không tự gọi server. Chưa nối lần nào thì chỉ ghi "Server".
- **Giao diện trang web** ([máy tính](giao-dien/anh/e7-web-may-tinh.jpg), [điện thoại](giao-dien/anh/e8-web-dien-thoai.jpg), [phần cài đặt](giao-dien/anh/e10-web-cai-dat.jpg)): cùng cái vịnh với màn hình. Trời theo giờ (ngày, chiều từ 17:00, đêm từ 22:00) và có mưa khi thời tiết báo mưa. Nội dung nằm trong các tầng nước sâu dần: đang diễn ra, album, cài đặt, mạng, thiết bị. Phần cài đặt chia nhóm và đặt tên như trên panel. Chỉ dùng màu phẳng, chuyển động tắt khi máy bật giảm chuyển động.
- **Thẻ trên trang web:** mỗi việc đang diễn ra là một thẻ có nút tròn; ô "Mở nhạc", "Thêm lời nhắc" và "Hẹn giờ" đứng cuối, mở bảng nhập. Bỏ thì nút X đổi thành "Bỏ?" màu đỏ, bấm lần nữa mới bỏ.
- **Trang web của panel:** ô ở nhóm Mạng ghi địa chỉ, chạm thì mở [màn có mã QR và mã PIN](giao-dien/anh/e2-trang-web.png).
- **Album:** ảnh phủ kín màn, [vuốt ngang để đổi](giao-dien/anh/e3-album-dang-vuot.png), chạm để ẩn hoặc hiện dải trên. Giữa dải là nút "Hiện ở màn chờ"; phía dưới là nút [chọn ảnh này cho màn chờ](giao-dien/anh/e9-album-chon-anh.png), vàng khi đã chọn. [Chưa có ảnh](giao-dien/anh/e5-album-trong.png) thì màn chỉ đường tới trang web.
- **Chọn ứng dụng cho cử chỉ 2 ngón:** ba hàng bốn ô, đủ cho "Không mở gì" và tối đa 11 ứng dụng.
- "Tiếng ting khi nối" chỉ tắt tiếng báo phiên thoại. Chuông hẹn giờ và lời nhắc vẫn kêu.
- **Giờ im lặng:** mũi tên hai bên đổi nửa tiếng, giữ thì chạy tiếp, nhả tay mới lưu. Hai giờ không được trùng nhau.
- Nghỉ màn sau 30 giây, 1, 5, 10 phút, hoặc không nghỉ. Nói "tắt màn hình" thì vẫn nghỉ.
- **Cỡ chữ:** Nhỏ bớt 12%, Lớn thêm 12%, Rất lớn thêm 25%. Chữ trên 30 px chỉ thêm bớt bằng chữ 30 px, chữ trên 60 px giữ nguyên. Ở mức Nhỏ, chữ 20 px còn 18 px.
- **Khởi động lại** và **Xóa mọi cài đặt** phải giữ đủ 3 giây, nhả sớm hoặc trượt ra ngoài thì hủy. Xóa thì mất Wi-Fi, server, nơi ở, ghim, lời nhắc, mọi mức đã chỉnh và cache nhạc; panel giữ lại định danh nên server vẫn nhận ra. Không quên được Wi-Fi thì dừng, chưa xóa gì.
- Bản sim xóa thật các file `~/.vela_*`, rồi thoát thay cho khởi động lại.

### Thoại

| Đang nghe | Đang nghĩ | Thoại trên màn khác |
| --- | --- | --- |
| ![](giao-dien/anh/11-thoai-nghe.png) | ![](giao-dien/anh/12-thoai-nghi.png) | ![](giao-dien/anh/16-thoai-tren-nhac.png) |

| Trả lời thời tiết | Trả lời hẹn giờ | Trả lời âm lượng |
| --- | --- | --- |
| ![](giao-dien/anh/13-tra-loi-thoi-tiet.png) | ![](giao-dien/anh/14-tra-loi-hen-gio.png) | ![](giao-dien/anh/15-tra-loi-am-luong.png) |

### Thiết lập ban đầu

Mỗi bước trời sáng thêm một nấc, con thuyền tiến dần tới chỗ của nó trên màn chính. Bắt đầu khi panel chưa có địa chỉ server.

| 1. Xin chào | 2. Chọn Wi-Fi | Nhập mật khẩu |
| --- | --- | --- |
| ![](giao-dien/anh/17-xin-chao.png) | ![](giao-dien/anh/18-chon-wifi.png) | ![](giao-dien/anh/19-mat-khau.png) |

| Sai mật khẩu | Đang kết nối | 3. Địa chỉ server |
| --- | --- | --- |
| ![](giao-dien/anh/20-sai-mat-khau.png) | ![](giao-dien/anh/21-dang-noi.png) | ![](giao-dien/anh/22-server.png) |

| Không tìm thấy server | 4. Mã đăng ký | 5. Xong |
| --- | --- | --- |
| ![](giao-dien/anh/23-server-loi.png) | ![](giao-dien/anh/24-ma-dang-ky.png) | ![](giao-dien/anh/25-xong.png) |

- Màn Wi-Fi và Server mở từ tấm cài đặt nhanh và Cài đặt dùng chung các màn này, có thêm nút quay lại, Device ID và phiên bản. Mạng đang dùng tô xanh: lúc thiết lập, chạm vào nó để đi tiếp; trong Cài đặt, chạm vào nó để quên mạng.
- Mật khẩu ẩn sẵn, chạm con mắt để hiện. Phím `abc` đổi bàn phím số sang bàn phím chữ.
- Địa chỉ server được thử ngay khi nhập. Không nối được thì giữ địa chỉ cũ.
- Màn mã tự sang "Xong rồi" khi mã được nhập trên trang quản trị. Chạm màn hình để rời đi. Màn này cũng tự mở khi gọi trợ lý mà thiết bị chưa đăng ký.

### Màn chờ

Bật sau 60 giây không dùng, đổi được ở nhóm Màn chờ trong Cài đặt. Chạm hoặc gọi trợ lý thì trở về màn đang mở; nếu là màn ứng dụng hay màn ghim thì về màn chính.

| Chiều, 17:00–22:00 | Ngày, 6:00–17:00 | Đêm, 22:00–6:00 |
| --- | --- | --- |
| ![](giao-dien/anh/26-cho-chieu.png) | ![](giao-dien/anh/27-cho-ngay.png) | ![](giao-dien/anh/28-cho-dem.png) |

| Đang hẹn giờ | Đang phát nhạc |
| --- | --- |
| ![](giao-dien/anh/29-cho-hen-gio.png) | ![](giao-dien/anh/30-cho-nhac.png) |

- Ảnh lấy từ album hoặc bộ [phong cảnh](kien-truc.md#ảnh-phong-cảnh) tự thay mới, chọn ở **Cài đặt → Màn chờ → Ảnh màn chờ**, cùng thời gian đổi ảnh: 30 giây, 5 phút, 30 phút, 1 giờ.
- Với album, có ảnh được chọn thì khung ảnh chỉ chạy các ảnh đó, một ảnh thì đứng yên; không chọn ảnh nào thì chạy cả album.
- Có ảnh thì từ 6:00 đến 22:00 màn chờ là [khung ảnh](giao-dien/anh/e6-cho-khung-anh.png): hết giờ thì ảnh sau trượt vào trong 0,7 giây, giờ cỡ 150 ở góc trái dưới trên nền tối dần. Hẹn giờ, nhạc và lời nhắc chưa xem được ưu tiên hơn ảnh. Ban đêm vẫn là đồng hồ nền đen. Vào lại màn chờ khi ảnh chưa đủ giờ thì hiện tiếp ảnh đó. Nút ở màn Album cũng bật tắt được phần album.
- Slogan (tối đa 60 ký tự) hiện ở mặt đồng hồ, một dòng cỡ 20–26 ở khe giữa giờ và phút, và ở khung ảnh, tối đa hai dòng cỡ 20–40 ngay trên giờ. Hẹn giờ, nhạc và lời nhắc chưa xem thì ẩn slogan.
- Đang hẹn giờ được ưu tiên hơn nhạc. Mực nước là phần thời gian còn lại.
- Có lời nhắc thì hiện chuông và giờ nhắc ở góc phải dưới.
- Đang không làm phiền thì có mặt trăng `#a78bff` ở góc phải trên. Lời nhắc tới giờ lúc này hiện luôn trên màn chờ, đèn nền không đổi.
- Vào màn chờ: màn đang mở thu thành đĩa tròn về mặt trời hoặc mặt trăng của màn chờ trong 1,1 giây, đèn nền giảm dần theo. Đang có nhạc thì thu về tâm đĩa than, có lời nhắc chưa xem thì về cái chuông, hẹn giờ thì về giữa màn. Chạm trong lúc này là thoát luôn.
- Chạm để thoát: màn chính nở từ chỗ chạm trong 0,65 giây, đèn nền sáng dần. Gọi trợ lý, đến giờ nhắc hay báo lỗi thì tắt màn chờ ngay, không có hiệu ứng.
- Đèn nền tối đa 30 %, ban đêm 10 %, đổi được ở nhóm Màn chờ trong Cài đặt. Mức người dùng chọn thấp hơn thì giữ mức đó.
- Chữ số cỡ 440, baseline 336 và 690, x = 26, giãn chữ −20. Mặt nước ở y = 560.

### Đến giờ nhắc, hết giờ hẹn

Phủ kín màn đang mở. Chuông thay chỗ Orb nên màn này không có Orb.

| Đang reo | Nội dung dài | Đã yên, chưa ai chạm |
| --- | --- | --- |
| ![](giao-dien/anh/31-nhac.png) | ![](giao-dien/anh/32-nhac-dai.png) | ![](giao-dien/anh/33-nhac-da-qua.png) |

| Ban đêm, 22:00–6:00 | Hết giờ hẹn | Màn chờ khi chưa ai xem |
| --- | --- | --- |
| ![](giao-dien/anh/34-nhac-dem.png) | ![](giao-dien/anh/35-het-gio.png) | ![](giao-dien/anh/36-cho-nhac-chua-xem.png) |

- Reo 8 giây: chuông lắc ±14°, vòng âm lan ra từng nấc 0,4 giây. Sau đó đứng yên, dòng trên ghi thêm "12 phút trước".
- Chạm bất kỳ đâu để tắt, kể cả ở màn chờ. Còn cái khác chưa xem thì hiện tiếp cái đó, nhớ tối đa bốn cái.
- Tắt từ đánh thức thì có nút micro ở góc phải trên. Gọi trợ lý được ngay trên màn này, ví dụ để hoãn.
- Chữ chọn cỡ lớn nhất vừa khung 650×326: 150, 96, 72, 56, 40. Ở màn chờ là khung 420×210, từ cỡ 96.
- Tâm chuông và các vòng `540,540`, bán kính vòng 560, 400, 250. Ở màn chờ: `560,560`, bán kính 330, 220.
- Hết giờ hẹn ban đêm: nền đen như lời nhắc, chữ xanh.

### Báo thức và bản tin buổi sáng

| Báo thức đang reo | Bản tin |
| --- | --- |
| ![](giao-dien/anh/b1-bao-thuc.png) | ![](giao-dien/anh/b2-ban-tin.png) |

- **Báo thức** là lời nhắc có `wake_up`, đặt bằng giọng nói. Trong 60 giây đầu nhạc to dần, trời chuyển từ đêm sang sáng theo 24 nấc, mặt trời mọc dần. Màn đang nghỉ thì đèn nền cũng sáng dần từ 5 %.
- Nhạc lấy từ YouTube Music, tới âm lượng đã chọn nhưng ít nhất 30 %. Nhạc đứng im 20 giây, hoặc báo lỗi, thì kêu chuông mỗi 1,5 giây.
- Reo tối đa 10 phút. "Ngủ thêm 10 phút" hoãn lại; chạm chỗ khác là dậy. Lời nhắc và hẹn giờ tới trong lúc này đợi báo thức tắt mới hiện.
- Panel bật lại mà lỡ báo thức quá 30 phút thì chỉ hiện như lời nhắc thường.
- **Bản tin** mở khi chạm để dậy từ 4 đến 11 giờ sáng: ngày, ngày âm, thời tiết, tối đa ba lời nhắc còn lại trong ngày. Server đọc, Orb và phụ đề nằm trên mặt biển. Đọc xong thì nghe tiếp 15 giây để hỏi thêm.
- Không gọi được server thì chỉ hiện chữ, không báo lỗi. Chạm, hoặc yên một phút, thì về màn chính.

### Báo lỗi khi gọi trợ lý

Sóng đỏ dâng từ đáy, đội Orb đã mất màu và mang hình của lỗi. Nổi trên mọi màn, lớp phủ tối như lúc thoại.

| Mất Wi-Fi | Không gọi được server | Server chưa nhận thiết bị |
| --- | --- | --- |
| ![](giao-dien/anh/37-loi-wifi.png) | ![](giao-dien/anh/38-loi-server.png) | ![](giao-dien/anh/39-loi-tu-choi.png) |

| Bị ngắt giữa chừng | Trên màn khác | Micro hỏng |
| --- | --- | --- |
| ![](giao-dien/anh/40-loi-bi-ngat.png) | ![](giao-dien/anh/41-loi-tren-nhac.png) | ![](giao-dien/anh/42-loi-micro.png) |

- **Sóng cao, có nút:** lỗi người dùng phải xử lý. Ở lại 60 giây.
- **Sóng thấp, không nút:** chỉ cần gọi lại. Tự rút sau 8 giây.
- Chạm ngoài nút để đóng. Gọi trợ lý lại thì sóng tự rút.
- Hai lỗi dùng chung kiểu sóng cao: "Chưa có địa chỉ server" (nút "Đặt địa chỉ") và "Không mở được phiên thoại" (kèm lý do, nút "Thử lại").
- Tên lỗi cỡ 48, dòng giải thích cỡ 28, sóng dâng trong 0,6 giây.

## 3. Kích thước

Nhãn trong ảnh ghi `x,y rộng×cao` theo px màn hình. Khung đo khai báo trong [`kich-thuoc.html`](giao-dien/kich-thuoc.html).

| Màn chính | Nhạc |
| --- | --- |
| ![](giao-dien/anh/do-chinh.png) | ![](giao-dien/anh/do-nhac.png) |

| Thoại |
| --- |
| ![](giao-dien/anh/do-thoai.png) |

### Chữ

Font duy nhất: `fonts/Montserrat-Medium.ttf`. LVGL và trình duyệt tính chiều cao dòng khác nhau, nên **đặt chữ theo đường chân chữ (baseline)**, đừng chép tọa độ `y` của khung.

| Chữ | Cỡ | x | Baseline y | Ghi chú |
| --- | --- | --- | --- | --- |
| Giờ, số trả lời lớn | 206 | 32 | 246 | giãn chữ −9 px |
| Ngày, nhãn trả lời | 30 | 40 | 304 | |
| Tên mạng, mô tả thời tiết | 24 | | | nằm trong header |
| Nhiệt độ | 42 | | | thời tiết canh phải tại x = 680, có micro thì 616 |
| Tên bài trong ô nhạc | 42 | 50 | 488, 538 | tối đa hai dòng, rộng 230 |
| Ca sĩ trong ô nhạc | 24 | 50 | 524 hoặc 572 | ngay dưới tên bài một hoặc hai dòng |
| Số trong ô nhỏ / ô lớn | 50 / 64 | ô + 22 | | ô lớn: khi không có nhạc |
| Nhãn trong ô nhỏ / ô lớn | 24 / 28 | ô + 22 | | |
| Số / nhãn khi ba ô chồng nhau | 34 / 20 | ô + 22 | | không theo cỡ chữ đã chọn |
| Tên bài ở màn nhạc | 72 | 40 | 488 | giãn chữ −2 px |
| Ca sĩ ở màn nhạc | 30 | 42 | 536 | |
| Thời gian ở màn nhạc | 24 | canh phải 680 | 533 | |
| Tiêu đề cài đặt | 36 | 92 | 63 | |
| Tên và phần trăm trên thanh mức | 30 / 46 | ô + 108, canh phải ô + 646 | giữa thanh | cài đặt nhanh và Cài đặt |
| Phần trăm trên cột ở màn ghim | 46 | giữa cột | 90 | |
| Câu người dùng nói | 24 | giữa màn | 643 | độ đục 78 % |
| Lời đáp | 30 | 60 đến 660 | 686 | |

### Khu ô ở màn chính

Vùng `24,424` đến `696,696`, khe 14, bo góc 28.

| Đang có | Bố cục |
| --- | --- |
| Nhạc và cả hai ô nhỏ | nhạc 394×272; bên phải hai ô 264×129 xếp dọc |
| Nhạc và một ô nhỏ | nhạc 394×272; ô kia 264×272 |
| Chỉ nhạc | nhạc 672×272 |
| Lời nhắc và hẹn giờ | hai ô 329×272 đặt cạnh nhau |
| Chỉ một trong hai | một ô 672×272 |
| Thêm việc cần làm | xem [Việc cần làm](#việc-cần-làm) |
| Không có gì | bỏ cả khu, chỉ còn cảnh |

- **Ô lời nhắc:** chỉ hiện mục gần nhất; không phải hôm nay thì ghi ngày trước nội dung, ví dụ "Mai: Mang ô đi làm". Chạm để mở màn lời nhắc.
- **Ô hẹn giờ:** nền màu tối, phần màu sáng phủ từ trái sang, rộng = thời gian còn lại / tổng. Cập nhật mỗi giây.
- **Ô nhạc:** nút tròn 84 px ở `24,166` trong ô để dừng hoặc phát tiếp, vùng chạm rộng thêm 12 px mỗi bên; chạm chỗ khác trong ô thì mở màn nhạc. Tên ca sĩ nằm ngay dưới tên bài.
- **Đĩa trong ô nhạc:** bán kính 138, tâm cách mép phải ô 44 px, cách mép trên 136 px, cắt theo ô.

### Đĩa nhạc

Vẽ theo bán kính `r`: đĩa `#1a1530`; ba vành `#3a3158` ở 0,88 r, 0,76 r, 0,64 r, nét 0,018 r; nhãn giữa 0,5 r chia hai màu theo đường lượn; lỗ giữa 0,07 r. Ở màn nhạc: tâm `490,164`, r = 292, tràn ra ngoài màn.

Có ảnh bìa thì nhãn giữa là ảnh bìa. Nhãn quay khi có tiếng, 12 giây một vòng, và đứng lại khi dừng hoặc khi màn bị che. Áp dụng cho màn nhạc, ô nhạc, màn chờ và thanh đang phát.

### Nút ở màn nhạc

Năm nút 100×100, tâm y = 652: xáo trộn x = 84, bài trước 212, phát/dừng 360 (nền sáng), bài sau 508, lặp một bài 636. Xáo trộn và lặp mờ 50 % khi tắt.

- Kéo hoặc chạm thanh tiến độ để tua: vùng chạm cao 56, thả tay mới tua.
- "Bài trước" sau 3 giây đầu thì nghe lại từ đầu bài.
- Hết bài thì sang bài kế; đang bật lặp thì phát lại bài đó.
- Lệnh đi qua `music_command()` trong `music_data.c`: tới trình phát thật, hoặc `demo_music.c` ở chế độ demo.

### Icon

Lấy từ Material Design Icons, chỉ nhúng những hình đang dùng (`fonts/mdi-subset.ttf`). Tên và mã nằm trong `src/platform/icons_table.c`.

| Chỗ dùng | Cỡ |
| --- | --- |
| Wi-Fi và mặt trăng ở đầu màn chính | 34 |
| Nút ở đầu màn (quay lại, micro, tìm, danh sách) | 42 |
| Tầng ở màn tổng của Cài đặt, bánh răng ở cài đặt nhanh | 40 |
| Cột mức, thanh mức, ô ở cài đặt nhanh, nút ở ô nhạc | 56 |

## 4. Màu

### Dùng chung

| Vai trò | Mã |
| --- | --- |
| Nền tối, chữ trên ô sáng | `#1a1530` |
| Chữ sáng | `#fff3e2` |
| Ô lời nhắc | `#ffc15a` |
| Ô hẹn giờ: còn lại / đã trôi | `#7fe0b8` / `#4b9c80` |
| Ô ghim và cài đặt nhanh: tắt / bật, mức âm lượng | `#30294f` / `#8fd3ff` |
| Cột độ sáng | `#ffc15a` |
| Lớp phủ khi thoại | `#0b0920` |
| Trả lời hẹn giờ / âm lượng | `#23785d` / `#2468a6` |
| Bài mẫu 1: nền, màu phụ | `#c23a3f`, `#ffc15a` |
| Bài mẫu 2: nền, màu phụ | `#1c6b80`, `#f2e3c4` |

### Cảnh nền

Mỗi cảnh có bốn ảnh nền tách sẵn, không có chữ, ô hay mưa. Đây là của Vịnh biển:

| Chiều | Ngày | Đêm | Ngày mưa |
| --- | --- | --- | --- |
| ![](../assets/nen/chieu.png) | ![](../assets/nen/ngay.png) | ![](../assets/nen/dem.png) | ![](../assets/nen/ngay-mua.png) |
| chữ `#fff3e2` | chữ `#ffffff` | chữ `#dbe2ff` | chữ `#ffffff` |

Ảnh nhúng sẵn trong firmware, không vẽ lại cảnh lúc chạy. Mỗi ảnh giải nén ra 720×720×4 = 2,07 MB, chỉ cần giữ một ảnh trong RAM.

**Mưa** là lớp riêng phủ lên cảnh: 54 vạch, mỗi vạch lệch `−5,+23` px, nét 3 px, `#ffd9cf` độ đục 50 %, trôi `−26,+120` px mỗi giây. Firmware vẽ 25 hình/giây và chỉ làm mới vùng quanh từng vạch. Ở màn chính, mưa nằm dưới chữ và ô.

Cách chọn cảnh ở ba màn chính (`scene_for()`):

| Giờ | Trời quang | Có mây | Mưa |
| --- | --- | --- | --- |
| 6:00–17:00 | Ngày | Ngày mưa, không vạch mưa | Ngày mưa + mưa |
| 17:00–19:00 | Chiều | Chiều | Chiều + mưa |
| 19:00–6:00 | Đêm | Đêm | Đêm + mưa |

## 5. Thoại

```mermaid
stateDiagram-v2
    [*] --> Rảnh
    Rảnh --> Nghe: "Alexa" hoặc nút micro
    Nghe --> Nghĩ: có chữ ASR
    Nghĩ --> TrảLời: bắt đầu TTS
    TrảLời --> Nghe: đọc xong, phiên còn mở
    Nghe --> Rảnh: phiên kết thúc
```

| Trạng thái firmware | Orb (màu chính, màu phụ) | Dòng nhỏ | Dòng lời đáp |
| --- | --- | --- | --- |
| `VOICE_IDLE` | ẩn | ẩn | ẩn |
| `VOICE_LISTENING` | `#8fd3ff`, `#ff8d5c` | trống, chỉ có Orb | trống, hoặc phần còn lại của lời đáp vừa đọc |
| `VOICE_THINKING` | `#a78bff`, `#8fd3ff` | câu ASR | trống |
| `VOICE_SPEAKING` | `#ff8d5c`, `#ffc15a` | câu ASR | lời đáp |

Mẫu kết thúc sau một lượt cho dễ xem. Firmware thật nghe tiếp cho tới khi phiên đóng, xem [kien-truc.md](kien-truc.md#một-phiên-thoại).

### Lớp phủ và nội dung

Thứ tự từ dưới lên: màn đang mở, lớp trả lời, lớp phủ tối, Orb, phụ đề.

| Tình huống | Lớp phủ | Nội dung |
| --- | --- | --- |
| Thoại ở màn chính | 35 % | ẩn khu ô, giữ giờ và cảnh |
| Thoại ở các màn khác | 84 % | màn đang mở mờ phía sau |
| Trả lời bằng hình | 0 % | cảnh đổi, hoặc lớp trả lời phủ kín |

### Trả lời bằng hình

| Câu hỏi | Màn hình |
| --- | --- |
| Thời tiết | đổi sang cảnh tương ứng; chỗ giờ hiện nhiệt độ, chỗ ngày hiện tóm tắt |
| Âm lượng | nền `#1a1530`, màu dâng từ mức cũ lên mức mới trong 0,9 giây, số phần trăm lớn |
| Hẹn giờ | màu dâng kín màn, số phút lớn, nhãn là tên hẹn giờ |
| Nhạc, mở màn | chuyển sang màn đó |
| Câu khác | giữ màn hiện tại, chỉ có Orb và phụ đề |

### Orb

- Tâm `360,540`, bán kính 48. Bay lên từ `y = 780`, bán kính 26. Tốc độ tiến về đích 7 lần mỗi giây, tức khoảng 0,4 giây là tới nơi. Kết thúc thì đi ngược lại.
- Trong quả cầu là màu chính, bên trên có bốn lớp sóng: màu phụ, `#fff3e2`, `#6a3f9c`, `#1a1530`. Nghiêng −0,25 rad; lúc nghĩ thì xoay liên tục.
- Ba quầng quanh Orb dùng màu chính, độ đục 45 %, 24 %, 13 % từ trong ra, mép gợn theo biên độ.
- Biên độ 0 đến 1 điều khiển sóng và quầng: lúc nghe theo mức micro, lúc trả lời theo mức loa, lúc nghĩ khoảng 0,14. Mẫu dùng số giả lập.
- Công thức chính xác: hàm `frame()` và `ring()` trong `mau.html`.
- Vùng phải vẽ lại mỗi khung khoảng 180×180 px quanh tâm Orb.

### Phụ đề

- Lời đáp nằm trên một dòng, hiện dần từ trái sang phải sau một mép mờ 48 px. Mép này gần tới x = 660 thì cả dòng chuyển êm sang trôi trái với tốc độ đều, chữ cũ mờ dần ở mép trái. Mẫu `mau.html` vẫn là bản cũ, trượt theo từng tiếng.
- Mỗi ký tự chỉ vẽ một lần vào một băng chữ trong RAM (`caption.c`); mỗi khung hình chỉ chép phần đang thấy, vị trí tính theo thời gian và nội suy dưới một điểm ảnh.
- Tốc độ là độ rộng trung bình một tiếng trong 540 ms (`CAPTION_WORD_MS`), chậm bằng nửa giọng đọc cho dễ đọc. Máy đọc xong mà chữ chưa hết thì chữ chạy nốt trong lúc nghe, tới khi có câu nói mới; chạm để ngắt lời thì bỏ luôn. Đã hiện hết chữ và máy đang chờ nghe thì giữ thêm 1,5 giây rồi mờ dần và ẩn. Server chỉ gửi chữ theo câu (`llm` với lời của LLM, `tts:sentence_start` với lời đọc thẳng), không có mốc từng chữ, nên phụ đề không khớp từng tiếng với giọng đọc.
- Chữ ASR chỉ tới sau khi nói xong câu, vì vậy lúc nghe chỉ có Orb phản ứng.

## 6. Gắn vào firmware

| Phần | Nằm ở | Tình trạng |
| --- | --- | --- |
| Màn chính, header riêng | `home.c` | xong, thay `chat.c` |
| Khung vuốt, ba chấm | `home.c`, dùng cuộn có sẵn của LVGL | xong |
| Vuốt 2 ngón mở ứng dụng | `gestures.c`; đếm ngón và nhận hướng ở `src/platform/fingers.c` | xong trên sim; chưa thử trên bo |
| Vuốt từ đáy về màn chính | `screens.c` | xong; chưa thử độ nhạy sát mép trên bo |
| Chuyển màn, vào và ra màn chờ | `bloom.c`, gọi từ `screens.c` và `screensaver.c`; giữ ba ảnh cả màn, khoảng 6 MB, tới khi chạy xong | xong, chưa đo trên bo |
| Cảnh kéo dài hai bên | `pano.c`; Ruộng bậc thang và Thành phố giữ hai ảnh trong RAM, khoảng 4 MB | xong, chưa đo trên bo |
| Phố ứng dụng | `apps.c` | xong; Thời tiết, Hẹn giờ và Cài đặt có dữ liệu thật |
| Màn ghim, chọn ghim | `pins.c`, `pin_pick.c`, vị trí các ô `pin_grid.c`; cột mức `gauge.c` dùng chung với Cài đặt | xong |
| Cảnh nền, mưa, chọn cảnh | `scene.c`; ảnh nhúng thẳng từ `assets/nen/` | xong |
| Ô kính của Thành phố | `glass.c`; giữ thêm khoảng 5,5 MB RAM | xong, chưa đo trên bo |
| Các màn khác theo cảnh | `land.c`, `city.c`, `form.c` | xong, chưa đo trên bo |
| Khu ô, đĩa nhạc | `tiles.c`, `disc.c`; dữ liệu ở `music_data.h`, `reminder.h`, `countdown.h` | xong |
| Lớp thoại, phụ đề | `talk.c`, `orb.c` | xong |
| Báo lỗi | `fault.c`; loại lỗi lấy từ `voice_fault()` | xong |
| Đến giờ nhắc, hết giờ hẹn | `alert.c` | xong; tự hiện khi hẹn giờ hay lời nhắc tới giờ, kêu 7 hồi chuông |
| Mức micro, mức loa cho Orb | `voice_level()` | xong |
| Cài đặt nhanh | `quick.c`, nhận ngón tay từ `gestures.c`; thanh kéo ngang ở `slider.c`, dùng chung với Cài đặt | xong, chưa đo độ mượt trên bo |
| Cài đặt | `system_screen.c` (khung, màn tổng, số liệu), `system_groups.c` (tám nhóm); khởi động lại và xóa cài đặt ở `platform/power.c` | xong, chưa thử trên bo |
| Hẹn giờ | `countdown.c` (dữ liệu, tối đa ba), `timer_screen.c` | xong |
| Lời nhắc | `reminder.c` (dữ liệu, lặp lại, lưu; tối đa 16), `reminder_screen.c` | xong, lưu và reo ngay trên panel |
| Lịch | `lunar.c` (âm lịch, can chi, ngày lễ), `calendar_screen.c` | xong |
| Nhạc, tìm bài | `music.c`, `music_search.c`; nối trình phát ở `music_data.c` | xong |
| Khám phá, danh sách nhạc | `music_explore.c`, `music_list.c`; thanh đang phát, đĩa và bìa ở `music_parts.c` | xong; dữ liệu ở `library.c` |
| Lời bài hát | `lyrics_screen.c`; lời ở `lyrics.c` | xong |
| Trả lời bằng hình | `answer.c` | xong |
| Kịch bản demo | `demo.c`, `demo_music.c` | bật bằng `VELA_DEMO` |
| Xin chào, mã đăng ký, xong | `setup.c`; mảnh dùng chung ở `stage.c` | xong |
| Wi-Fi, địa chỉ server | `wifi_screen.c`, `server_screen.c`, `keyboard.c` | xong |
| Màn chờ | `screensaver.c` | xong |

`fonts_make()` nhớ tối đa 96 cỡ chữ (tính cả bốn mức cỡ chữ), `icon_font()` nhớ 64 cỡ.

### Dữ liệu còn thiếu

| Cần hiện | Tình trạng |
| --- | --- |
| Giờ, ngày, tên Wi-Fi, âm lượng, độ sáng, chữ ASR và lời đáp | có sẵn |
| Lời nhắc | xong, đặt bằng giọng nói qua [tool cho trợ lý](tool-thiet-bi.md#lời-nhắc), không dùng lời nhắc của server |
| Thời tiết | xong, lấy từ Open-Meteo: `net/weather.c`, `forecast.c`, `weather_screen.c`, `place_screen.c`. Câu trả lời bằng giọng nói vẫn do server lo, có thể lệch số |
| Hẹn giờ | đặt được ở màn hẹn giờ, màn ghim và bằng giọng nói; hết giờ có chuông |
| Tin tức | xong, lấy từ vela-server: `net/news.c`, `news_screen.c`, `news_page.c` |
| Loa Bluetooth | mới có giao diện, dữ liệu mẫu |
| Khám phá và danh sách nhạc | xong, trừ nhóm Đã nghe |
| Đổi âm lượng, mở màn, hẹn giờ bằng giọng nói | xong, qua [tool cho trợ lý](tool-thiet-bi.md) |

Theo nguyên tắc 5, phần chưa có dữ liệu thì ẩn. Vì vậy có thể dựng giao diện trước, nối dữ liệu sau. Chưa chọn nơi hoặc chưa lấy được thời tiết thì chọn cảnh theo giờ, coi như trời quang, và ẩn nhiệt độ.

## 7. Chưa chốt

| Vấn đề | Đề xuất |
| --- | --- |
| Ngắt lời khi máy đang nói. Micro tắt lúc loa phát nên không gọi "Alexa" được | chạm bất kỳ đâu trên màn hình (đang làm vậy) |
| Trạng thái `VOICE_CONNECTING` | Orb màu nghe, dòng nhỏ ghi "Đang kết nối" (đang làm vậy) |
| Lối vào màn Wi-Fi, server và chọn nơi | chạm ô Wi-Fi trong tấm cài đặt nhanh, hoặc các nhóm trong Cài đặt (đang làm vậy) |
| Mở lại từ đánh thức khi đã tắt | nói qua nút micro, hoặc chạm ô "Alexa" trong Cài đặt (đang làm vậy) |
| Orb và mưa cùng chạy | chưa đo trên bo; cần mỗi khung dưới 18 ms và tiếng không giật. Không đạt thì giảm theo thứ tự: bớt vạch mưa, hạ Orb còn 24 khung/giây, dùng chuỗi ảnh Orb vẽ sẵn |
| Vuốt ngang | chưa đo trên bo; mỗi khung vẽ lại cả màn, là thao tác nặng nhất hiện nay |
| Chữ số 440 px của màn chờ | chưa đo bộ nhớ và tốc độ vẽ trên bo; mỗi giây hẹn giờ vẽ lại hai chữ số |
