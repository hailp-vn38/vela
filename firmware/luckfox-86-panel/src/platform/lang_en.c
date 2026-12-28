/* Bản tiếng Anh của mọi chữ trên panel. Các chỗ %d, %s phải giữ đúng thứ tự như bản tiếng Việt */
#include "lang.h"

const phrase_t LANG_EN_PHRASE[] = {
    /* chung */
    { "Bật", "On" }, { "Tắt", "Off" }, { "Hủy", "Cancel" }, { "Thôi", "Cancel" }, { "Xong", "Done" }, { "Không", "Off" },
    { "Thử lại", "Try again" }, { "Hoàn tác", "Undo" }, { "Bắt đầu", "Start" }, { "Dừng", "Stop" }, { "Phát", "Play" },
    { "Đang tìm", "Searching" }, { "Đang dùng", "In use" }, { "Đang nối", "Connecting" }, { "dấu cách", "space" },
    { "Chưa có", "Nothing" }, { "Chưa đặt", "Not set" }, { "Chưa chọn", "Not set" }, { "Chưa nối", "Not connected" },
    { "Chưa kết nối", "Not connected" }, { "Chọn Wi-Fi", "Choose Wi-Fi" }, { "Chưa có giờ", "No clock yet" },
    { "Không mở được", "Can't open" }, { "Đang tắt", "Off" }, { "phút", "min" }, { "giờ", "hr" },
    { "%d giây", "%d sec" }, { "%d phút", "%d min" }, { "%d giờ", "%d hr" }, { "%d ngày", "%d days", "%d day" },

    /* ngày tháng */
    { "Thứ hai", "Monday" }, { "Thứ ba", "Tuesday" }, { "Thứ tư", "Wednesday" }, { "Thứ năm", "Thursday" },
    { "Thứ sáu", "Friday" }, { "Thứ bảy", "Saturday" }, { "Chủ nhật", "Sunday" },
    { "thứ hai", "Mon" }, { "thứ ba", "Tue" }, { "thứ tư", "Wed" }, { "thứ năm", "Thu" }, { "thứ sáu", "Fri" }, { "thứ bảy", "Sat" }, { "chủ nhật", "Sun" },
    { "T2", "Mon" }, { "T3", "Tue" }, { "T4", "Wed" }, { "T5", "Thu" }, { "T6", "Fri" }, { "T7", "Sat" }, { "CN", "Sun" },
    { "Thứ", "" }, { "Chủ", "" },             /* tờ lịch: tiếng Việt hai dòng, tiếng Anh một dòng */
    { "hai", "Mon" }, { "ba", "Tue" }, { "tư", "Wed" }, { "năm", "Thu" }, { "sáu", "Fri" }, { "bảy", "Sat" }, { "nhật", "Sun" },
    { "Mai", "Tomorrow" }, { "Hôm sau", "Next day" }, { "Hôm nay", "Today" }, { "Nay", "Today" },

    /* âm lịch */
    { "%d/%d âm", "%d/%d lunar" }, { "âm lịch", "lunar" }, { "ngày %s", "%s day" }, { "tháng %s%s, %s", "month %s%s, %s" }, { " nhuận", " (leap)" },
    { "tháng %s – %s âm", "lunar month %s – %s" }, { "tháng %s âm", "lunar month %s" },
    { "Giêng", "1" }, { "Hai", "2" }, { "Ba", "3" }, { "Tư", "4" }, { "Năm", "5" }, { "Sáu", "6" },
    { "Bảy", "7" }, { "Tám", "8" }, { "Chín", "9" }, { "Mười", "10" }, { "Mười một", "11" }, { "Chạp", "12" },
    { "Giáp", "Wood" }, { "Ất", "Wood" }, { "Bính", "Fire" }, { "Đinh", "Fire" }, { "Mậu", "Earth" },
    { "Kỷ", "Earth" }, { "Canh", "Metal" }, { "Tân", "Metal" }, { "Nhâm", "Water" }, { "Quý", "Water" },
    { "Tý", "Rat" }, { "Sửu", "Buffalo" }, { "Dần", "Tiger" }, { "Mão", "Cat" }, { "Thìn", "Dragon" }, { "Tỵ", "Snake" },
    { "Ngọ", "Horse" }, { "Mùi", "Goat" }, { "Thân", "Monkey" }, { "Dậu", "Rooster" }, { "Tuất", "Dog" }, { "Hợi", "Pig" },
    { "Mùng 1 Tết", "Lunar New Year" }, { "Mùng 2 Tết", "Tet, day 2" }, { "Mùng 3 Tết", "Tet, day 3" },
    { "Rằm tháng Giêng", "First full moon" }, { "Giỗ Tổ Hùng Vương", "Hung Kings' Day" }, { "Phật Đản", "Buddha's Birthday" },
    { "Tết Đoan Ngọ", "Doan Ngo Festival" }, { "Vu Lan", "Vu Lan Festival" }, { "Trung thu", "Mid-Autumn Festival" },
    { "Ông Công, ông Táo", "Kitchen Gods' Day" }, { "Tết Dương lịch", "New Year's Day" }, { "Quốc tế Phụ nữ", "Women's Day" },
    { "Ngày Thống nhất", "Reunification Day" }, { "Quốc tế Lao động", "Labour Day" }, { "Quốc tế Thiếu nhi", "Children's Day" },
    { "Quốc khánh", "National Day" }, { "Phụ nữ Việt Nam", "Vietnamese Women's Day" }, { "Nhà giáo Việt Nam", "Teachers' Day" },
    { "Giáng sinh", "Christmas" }, { "Giao thừa", "Lunar New Year's Eve" },
    { "Rằm", "Full moon" }, { "Rằm tháng %s", "Full moon, month %s" }, { "Mùng một", "New moon" },     /* bản dịch câu sau phải bắt đầu bằng bản dịch của "Rằm" */
    { "Tết %s còn %d ngày", "%s New Year in %d days" }, { "%s là %s", "%s: %s" }, { "%s sau %d ngày", "%s in %d days" },

    /* thời tiết, nơi ở */
    { "Trời nắng", "Sunny" }, { "Trời quang", "Clear" }, { "Có mây", "Some clouds" }, { "Nhiều mây", "Cloudy" }, { "Sương mù", "Fog" },
    { "Có tuyết", "Snow" }, { "Mưa nhỏ", "Light rain" }, { "Mưa to", "Heavy rain" }, { "Có dông", "Storms" }, { "Mưa", "Rain" },
    { "%s24 giờ tới không mưa", "%sNo rain for 24 hours" }, { "%s%s suốt 24 giờ tới", "%s%s for the next 24 hours" },
    { "%s%s đến %02d:00", "%s%s until %02d:00" }, { "%s%s từ %02d:00", "%s%s from %02d:00" }, { "%s%s từ %02d:00 đến %02d:00", "%s%s from %02d:00 to %02d:00" },
    { "%s, lúc %02d:%02d", "%s, at %02d:%02d" }, { "cảm giác", "feels like" }, { "độ ẩm", "humidity" }, { "gió", "wind" },
    { "Chưa lấy được", "Can't load" }, { "Đang lấy", "Loading" }, { "thời tiết", "the weather" },
    { "Mình đang tự thử lại.\nKiểm tra Wi-Fi nếu chờ lâu.", "Trying again automatically.\nCheck Wi-Fi if this takes long." },
    { "Bạn ở đâu?", "Where are you?" }, { "Nơi khác", "Other" }, { "Dữ liệu thời tiết của Open-Meteo.com", "Weather data by Open-Meteo.com" },
    { "Tên nơi ở", "Place name" }, { "Chọn nơi", "Pick a place" }, { "Chưa có số", "No data" },
    { "Chưa tìm được, kiểm tra Wi-Fi", "Search failed, check Wi-Fi" }, { "Không thấy nơi này, thử tên khác", "Not found, try another name" },

    /* màn chính, ứng dụng, ghim */
    { "Chưa có mạng", "No network" }, { "Nhạc", "Music" }, { "Thời tiết", "Weather" }, { "Lịch", "Calendar" }, { "Lời nhắc", "Tasks" },
    { "Hẹn giờ", "Timer" }, { "Tin tức", "News" }, { "Cài đặt", "Settings" }, { "Khám phá", "Explore" }, { "%d ảnh", "%d photos", "%d photo" },
    { "Âm lượng", "Volume" }, { "Độ sáng", "Brightness" }, { "Hẹn nhanh", "Quick timer" }, { "Nghỉ màn", "Sleep" }, { "Nghỉ", "Sleep" },
    { "Im lặng", "Quiet" }, { "Chưa phát", "Not playing" }, { "Sửa ghim", "Edit pins" }, { "Đã bỏ %s", "%s removed" },
    { "Cần 1 cột trống", "Needs 1 column" }, { "Cần 2×2 ô trống", "Needs 2×2 free" }, { "Cần 2 ô ngang", "Needs 2 wide" }, { "Thêm gì?", "Add what?" },

    /* lời nhắc, hẹn giờ, báo thức */
    { "sắp đến giờ", "due now" }, { "còn %ld phút", "in %ld min" }, { "còn %ld giờ %ld phút", "in %ld hr %ld min" }, { "còn %ld giờ", "in %ld hr" },
    { "hằng ngày", "every day" }, { "T2 đến T6", "Mon to Fri" }, { "trừ %s", "except %s" },
    { "Lùi 15 phút", "Snooze 15 min" }, { "Bỏ lần này", "Skip once" }, { "Bỏ hẳn", "Delete" }, { "Bỏ nhắc", "Delete" }, { "Đã bỏ", "Deleted" },
    { "gì phải nhớ", "coming up" }, { "Nói “Alexa” rồi bảo", "Say “Alexa”, then" }, { "Chạm micro rồi nói", "Tap the mic, then say" },
    { "“7 giờ sáng mai", "“Tomorrow at 7 am" }, { "nhắc mình mang ô”", "remind me to call mom”" }, { "%d việc", "%d items", "%d item" },
    { "Đang dừng", "Paused" }, { "đang dừng", "paused" }, { "reo lúc %02d:%02d", "rings at %02d:%02d" }, { "+1 phút", "+1 min" },
    { "Hết %d giây", "%d sec up" }, { "Hết %d phút", "%d min up" }, { "Hết %d giờ", "%d hr up" }, { "Chạm để tắt", "Tap to stop" },
    { "%s, %d phút trước", "%s, %d min ago" }, { "%s, %d giờ trước", "%s, %d hr ago" }, { "%s, %d ngày trước", "%s, %d days ago", "%s, %d day ago" },
    { "Ngủ thêm 10 phút", "Snooze 10 min" }, { "Chạm để dậy", "Tap to wake" },

    /* bản tin sáng */
    { "Mùng %d", "Day %d" }, { "%s tháng %s%s âm lịch%s%s", "%s, lunar month %s%s%s%s" },
    { "%s bây giờ %d độ, hôm nay từ %d đến %d độ. ", "%s is %d degrees now, %d to %d degrees today. " },
    { "Hôm nay bạn không có lời nhắc nào. ", "You have no tasks today. " },
    { "Hôm nay bạn có %d lời nhắc. ", "You have %d tasks today. ", "You have %d task today. " },
    { "Và %d việc khác. ", "And %d more. " }, { "Chúc bạn một ngày tốt lành!", "Have a great day!" },
    { "Chưa có dự báo thời tiết", "No weather forecast yet" }, { "%s, %d đến %d°", "%s, %d to %d°" }, { "Hôm nay không có lời nhắc", "No tasks today" },

    /* tin tức */
    { "vừa xong", "just now" }, { "%ld phút trước", "%ld min ago" }, { "%ld giờ trước", "%ld hr ago" }, { "%ld ngày trước", "%ld days ago", "%ld day ago" },
    { "Server chưa lấy tin", "No news fetched yet" }, { "Lấy lúc %02d:%02d", "Updated %02d:%02d" }, { "Tin từ %02d:%02d", "News from %02d:%02d" },
    { "Tin từ %02d:%02d hôm qua", "From %02d:%02d yesterday" }, { "Tin từ %02d:%02d ngày %d/%d", "News from %02d:%02d, %d/%d" },
    { "Không kết nối được tới server", "Can't reach the server" }, { "Server chưa cho phép thiết bị này", "The server hasn't approved this device" },
    { "Server chưa có phần tin tức", "The server has no news feature" }, { "Tin %d trên %d", "Story %d of %d" }, { "Tin sau", "Next" },
    { "%d tin mới", "%d new" }, { "Tin cũ", "Old news" }, { "Đang lấy tin", "Loading news" }, { "Chưa có tin", "No news yet" }, { "Chưa lấy được tin", "Can't load news" },
    { "Server chưa lấy được tin nào", "The server hasn't fetched any stories" }, { "Chưa đặt địa chỉ server", "Server address not set" }, { "Nghe", "Listen" },

    /* nhạc */
    { "Không chạy được trình phát nhạc", "Can't start the music player" }, { "Không tìm thấy bài này", "Song not found" },
    { "Mất mạng, chưa phát được", "No network, can't play" }, { "YouTube đang từ chối, thử lại sau", "YouTube refused, try later" },
    { "Không phát được bài này", "Can't play this song" }, { "Trình phát nhạc vừa dừng", "The music player stopped" }, { "Đang tìm…", "Searching…" },
    { "Gợi ý", "For you" }, { "Thịnh hành", "Trending" }, { "Nghệ sĩ", "Artists" }, { "Đã nghe", "Played" },
    { "Đang tìm lời", "Finding lyrics" }, { "Bài này không có lời", "No lyrics for this song" }, { "Đang hát", "Now" }, { "Lời", "Lyrics" },
    { "Chưa làm mới được, kiểm tra Wi-Fi", "Can't refresh, check Wi-Fi" }, { "Chưa tải được nhạc", "Can't load music" }, { "Đang tải nhạc", "Loading music" },
    { "Kiểm tra Wi-Fi rồi thử lại", "Check Wi-Fi and try again" }, { "Đang mở danh sách", "Opening list" }, { "Chưa mở được, kiểm tra Wi-Fi", "Can't open, check Wi-Fi" },
    { "Đang tải các bài", "Loading songs" }, { "Chưa tải được, kiểm tra Wi-Fi rồi mở lại", "Can't load, check Wi-Fi and reopen" },
    { "Tên bài, ca sĩ", "Song or artist" }, { "Chọn bài", "Pick a song" }, { "Không thấy bài này, thử tên khác", "Not found, try another name" },
    { "Bạn muốn nghe gì?", "What would you like to hear?" },

    /* loa Bluetooth */
    { "Đang nối %s", "Connecting to %s" }, { "Đang tìm loa", "Looking for speakers" }, { "Chạm loa để nối", "Tap a speaker" }, { "Chưa thấy loa nào", "No speakers found" },
    { "Bật loa, giữ nút Bluetooth trên loa\nđến khi đèn nháy.", "Turn the speaker on and hold its\nBluetooth button until it blinks." },
    { "Tìm lại", "Search again" }, { "Đã từng nối", "Used before" }, { "%d loa quanh đây", "%d speakers nearby", "%d speaker nearby" }, { "+%d loa", "+%d more" },
    { "Phát ở panel", "Play on panel" }, { "Loa khác", "Other" }, { "Quên loa", "Forget" }, { "Loa đang nối", "Connected speaker" },
    { "Đang phát %s", "Playing %s" }, { "Nhạc sẽ phát ra loa này", "Music will play here" }, { "Loa panel", "Panel speaker" },
    { "Thêm loa Bluetooth", "Add Bluetooth speaker" }, { "Âm lượng %d%%", "Volume %d%%" }, { "Phát nhạc ở", "Play music on" },
    { "%s chưa sẵn sàng. Giữ nút Bluetooth trên loa đến khi đèn nháy.", "%s isn't ready. Hold its Bluetooth button until it blinks." },
    { "%s đã ngắt, nhạc đang tạm dừng.", "%s disconnected, music is paused." }, { "%s đã ngắt.", "%s disconnected." },
    { "Mất loa Bluetooth", "Speaker lost" }, { "Không nối được loa", "Can't connect speaker" }, { "Nối lại", "Reconnect" }, { "Chọn loa khác", "Other speaker" },

    /* album, trang web */
    { "Không đọc được ảnh này", "Can't read this photo" }, { "Đã chọn cho màn chờ", "In the screensaver" }, { "Chọn cho màn chờ", "Use in screensaver" },
    { "Hiện ở màn chờ: Bật", "Screensaver: On" }, { "Hiện ở màn chờ: Tắt", "Screensaver: Off" }, { "Chưa có ảnh", "No photos yet" },
    { "Tải ảnh lên từ điện thoại hoặc máy tính, trong trang web của panel.", "Upload photos from a phone or computer, on the panel's web page." },
    { "Mở trang web của panel", "Open the web page" }, { "Trang web của panel", "Panel web page" }, { "Mã PIN", "PIN" }, { "Đổi mã", "Change PIN" },
    { "Mọi máy phải nhập lại", "Signs every device out" }, { "Quét mã, hoặc gõ vào trình duyệt cùng mạng", "Scan, or type this in a browser on the same network" },
    { "Panel chưa có mạng", "No network" }, { "Đang mở", "Starting" },
    { "Bật lên để xem panel từ điện thoại hoặc máy tính.", "Turn on to see the panel from a phone or computer." },
    { "Panel sẽ tự thử lại sau ít phút.", "The panel will try again in a few minutes." },
    { "Nối Wi-Fi hoặc cắm dây mạng để có địa chỉ.", "Connect Wi-Fi or a network cable to get an address." }, { "Chờ một chút.", "One moment." },
    { "Cho mở trang web", "Allow the web page" },

    /* thiết lập ban đầu, Wi-Fi, server */
    { "Xin chào", "Hello" }, { "Mình cần Wi-Fi và địa chỉ server\nđể bắt đầu.", "I need Wi-Fi and a server address\nto get started." },
    { "Mở trang quản trị, chọn Agent rồi nhập\nmã này. Mình sẽ tự vào tiếp.", "Open the admin page, pick an Agent and\nenter this code. I'll do the rest." },
    { "Xong rồi", "All set" }, { "Gọi thử nhé:\n\"Alexa, mấy giờ rồi?\"", "Give it a try:\n\"Alexa, what time is it?\"" },
    { "Muốn gọi mình, bạn bấm\nmicro ở góc trên nhé.", "To talk to me, tap the mic\nin the top corner." }, { "Về màn chính", "Go to home screen" },
    { "Mật khẩu của %s", "Password for %s" }, { "Sai mật khẩu, nhập lại nhé", "Wrong password, try again" }, { "Từ 8 ký tự", "8 characters or more" },
    { "Quên mạng này?", "Forget this network?" }, { "Mật khẩu đã lưu sẽ bị xóa.", "The saved password will be deleted." }, { "Giữ lại", "Keep" }, { "Quên mạng", "Forget" },
    { "Đã lưu", "Saved" }, { "Đang tìm mạng quanh đây", "Looking for networks" }, { "Không thấy mạng nào", "No networks found" }, { "Đang kết nối Wi-Fi", "Connecting to Wi-Fi" },
    { "Không tạo được cấu hình mạng", "Can't create the network profile" }, { "Mật khẩu phải dài 8-63 ký tự", "Password must be 8-63 characters" },
    { "Đã kết nối %s · IP %s", "Connected to %s · IP %s" }, { "Đã kết nối %s, đang chờ IP", "Connected to %s, waiting for IP" },
    { "Đã kết nối %s · IP 192.168.1.88", "Connected to %s · IP 192.168.1.88" }, { "Sai mật khẩu", "Wrong password" },
    { "Không kết nối được tới %s", "Can't connect to %s" }, { "Đã quên mạng %s", "Forgot %s" }, { "Đang kết nối %s…", "Connecting to %s…" },
    { "Địa chỉ chưa đúng, ví dụ 192.168.1.10", "Not a valid address, e.g. 192.168.1.10" }, { "Panel không lưu được địa chỉ này", "The panel couldn't save this address" },
    { "Địa chỉ server", "Server address" }, { "Device ID %s · bản %s", "Device ID %s · version %s" }, { "Đang kết nối %s", "Connecting to %s" },
    { "Không tìm thấy server ở địa chỉ này", "No server found at this address" },

    /* cài đặt */
    { "Nghỉ ngay", "Sleep now" }, { "Âm thanh", "Sound" }, { "Màn chờ", "Screensaver" }, { "Nơi ở và ngôn ngữ", "Place and language" },
    { "Sáng ban ngày", "Daytime brightness" }, { "Sáng ban đêm", "Night brightness" }, { "Sáng %d%%", "Brightness %d%%" }, { "Có bản mới", "Update ready" }, { "Chỉ cài bằng dây", "By cable only" },
    { "Wi-Fi, sóng yếu", "Wi-Fi, weak signal" }, { "Wi-Fi, sóng vừa", "Wi-Fi, fair signal" }, { "Wi-Fi, sóng khá", "Wi-Fi, good signal" }, { "Wi-Fi, sóng mạnh", "Wi-Fi, strong signal" },
    { "Luôn lắng nghe", "Always listening" }, { "Chạm micro để nói", "Tap the mic to talk" }, { "Im lặng ngay bây giờ", "Quiet right now" }, { "Tự bật mỗi đêm", "Turn on every night" },
    { "Báo thức và hẹn giờ vẫn reo.", "Alarms and timers still ring." }, { "Vuốt 2 ngón", "2-finger swipes" }, { "Cảnh nền", "Background" }, { "Vịnh biển", "Bay" }, { "Ruộng bậc thang", "Rice terraces" }, { "Thành phố", "City" },
    { "Ảnh màn chờ", "Screensaver photos" }, { "Để trống thì không hiện. Gõ có dấu trên trang web", "Leave empty to hide. Accents: use the web page" }, { "Chưa lưu được, thử lại", "Couldn't save, try again" }, { "Hiện ảnh", "Show photos" }, { "Phong cảnh", "Scenery" }, { "30 giây", "30 sec" }, { "5 phút", "5 min" }, { "30 phút", "30 min" }, { "1 giờ", "1 hour" }, { "Đổi ảnh sau", "Next photo after" },
    { "Trong album", "In the album" }, { "Chưa tải được, đang thử lại", "Couldn't download, retrying" }, { "Đang tải, còn %d ảnh", "Downloading, %d to go" },
    { "Thay bộ mới ngay", "Get a new set now" }, { "Lấy từ picsum.photos, hai tiếng thêm một ảnh mới", "From picsum.photos, one new photo every two hours" }, { "Ngôn ngữ", "Language" }, { "Giờ trên panel", "Panel clock" }, { "Múi giờ", "Time zone" },
    { "Đến %s", "Until %s" }, { "Không làm phiền", "Do not disturb" },
    { "Mạng", "Network" }, { "Trợ lý", "Assistant" }, { "Màn hình", "Display" }, { "Thiết bị", "Device" },
    { "Đang chờ mạng", "Waiting for network" }, { "Cả Wi-Fi, lời nhắc", "Wi-Fi, tasks too" }, { "Giữ tiếp", "Keep holding" }, { "Chưa làm được", "Didn't work" }, { "Giữ 3 giây", "Hold 3 seconds" },
    { "Loa Bluetooth", "Bluetooth speaker" },

    { "Cường độ sóng", "Signal strength" },
    { "Server, đã kết nối", "Server, connected" }, { "Server, không kết nối được", "Server, can't connect" }, { "Server, chưa mở được phiên", "Server, session refused" },
    { "Server, đang kết nối", "Server, connecting" }, { "Chưa đặt địa chỉ", "No address set" }, { "Gọi bằng \"%s\"", "Wake with \"%s\"" }, { "Đã tắt \"%s\"", "\"%s\" is off" },
    { "Tiếng ting khi nối", "Chime on connect" }, { "Nghỉ màn sau", "Sleep after" }, { "Cỡ chữ", "Text size" }, { "Nhỏ", "Small" }, { "Vừa", "Normal" }, { "Lớn", "Large" }, { "Rất lớn", "Largest" },
    { "Vuốt lên", "Swipe up" }, { "Vuốt xuống", "Swipe down" }, { "Vuốt sang trái", "Swipe left" }, { "Vuốt sang phải", "Swipe right" }, { "Không mở gì", "Nothing" },
    { "Dùng cho thời tiết", "Used for weather" }, { "Chọn nơi ở", "Pick a place" },
    { "Từ", "From" }, { "Đến", "Until" },
    { "Xóa mọi cài đặt", "Erase settings" }, { "Khởi động lại", "Restart" }, { "Đã chạy", "Uptime" }, { "Bộ nhớ còn trống", "Free memory" },
    { "Không có bản mới", "Up to date" }, { "Đang hỏi server", "Asking the server" }, { "Đang tải", "Downloading" }, { "Cài bản mới", "Install update" },
    { "Không hỏi được", "Can't check" }, { "Tải bản mới hỏng", "Download failed" }, { "Chờ panel rảnh", "Waiting until idle" },
    { "Luôn sáng", "Always on" }, { "Nghỉ sau ", "Sleeps after " }, { "%d hướng", "%d set" }, { "Bản ", "Version " },
    { "Hẹn gặp lại", "See you soon" }, { "Đang xóa cài đặt và khởi động lại", "Erasing settings and restarting" }, { "Đang khởi động lại", "Restarting" },

    /* việc cần làm */
    { "Việc cần làm", "To-do" }, { "Cần làm", "To-do" }, { "còn %d việc", "%d left" }, { "Còn %d việc", "%d left to do" }, { "Trống", "Empty" },
    { "Đã xong", "Done" }, { "Đã xong %d việc", "%d done" }, { "%d việc hôm nay", "%d today" }, { "Xem lại", "Review" }, { "Làm lại", "Put back" },
    { "Xong hết", "All" }, { "rồi", "done" }, { "việc gì", "to do" },
    { "“thêm mua sữa vào", "“add buy milk to" }, { "việc cần làm”", "my to-do list”" },

    /* thoại, báo lỗi */
    { "Đang kết nối", "Connecting" }, { "Mất Wi-Fi", "Wi-Fi lost" }, { "Panel đang không có mạng.", "The panel has no network." },
    { "Không gọi được server", "Can't reach the server" }, { "Server chưa nhận panel này", "Panel not approved yet" }, { "Chưa có địa chỉ server", "No server address" },
    { "Panel chưa biết gọi tới đâu.", "The panel doesn't know where to call." }, { "Đặt địa chỉ", "Set address" }, { "Không mở được phiên thoại", "Can't start a session" },
    { "Vừa bị ngắt giữa chừng", "We got cut off" }, { "Bạn gọi lại nhé.", "Please call again." }, { "Micro không thu được tiếng", "The mic isn't working" },
    { "Rút điện panel rồi cắm lại nhé.", "Unplug the panel, then plug it back in." }, { "%s không trả lời.", "%s isn't answering." },
    { "Thêm Device ID này trong trang quản trị:\n%s", "Add this Device ID on the admin page:\n%s" },
    { "Server chưa cho phép thiết bị này. Thêm Device ID trong trang quản trị.", "The server hasn't approved this device. Add its Device ID on the admin page." },
    { "Server từ chối token của thiết bị.", "The server rejected the device token." }, { "Server chưa sẵn sàng, thử lại sau.", "The server isn't ready, try again later." },
    { "Server từ chối kết nối.", "The server refused the connection." }, { "Chưa đặt địa chỉ server. Mở Cài đặt → Trợ lý.", "Server address not set. Open Settings → Assistant." },
    { "Địa chỉ server không hợp lệ.", "The server address isn't valid." },
    { "Không kết nối được tới server. Kiểm tra Wi-Fi và địa chỉ server.", "Can't reach the server. Check Wi-Fi and the server address." },
    { "Phản hồi của server không hợp lệ.", "The server sent an invalid reply." },
    { "Server trả địa chỉ không hỗ trợ (chỉ dùng được ws://).", "The server gave an unsupported address (only ws:// works)." },
    { "Không mở được kết nối thoại tới server.", "Can't open a voice connection to the server." }, { "Server không mở được phiên thoại.", "The server couldn't start a voice session." },
    { "Server vừa mở phiên đã đóng lại.", "The server closed the session right away." }, { "Server không đọc được tin.", "The server couldn't read the news aloud." },
    { "Không thu được âm thanh từ micro.", "No sound from the microphone." }, { "Mất kết nối tới server.", "Lost the connection to the server." },
};
const size_t LANG_EN_PHRASES = sizeof(LANG_EN_PHRASE) / sizeof(*LANG_EN_PHRASE);
