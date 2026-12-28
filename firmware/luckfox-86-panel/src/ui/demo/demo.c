#include "demo.h"
#include "alert.h"
#include "answer.h"
#include "caption.h"
#include "countdown.h"
#include "demo_music.h"
#include "driver.h"
#include "forecast.h"
#include "home.h"
#include "home_data.h"
#include "music_data.h"
#include "news_parts.h"
#include "reminder.h"
#include "screens.h"
#include "speaker.h"
#include "speakers.h"
#include "todo.h"
#include "voice.h"
#include "voice_demo.h"
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define SCENES 9
#define READ_MS 5000

static bool enabled;
static int next, playing = -1;
static uint32_t started;
static int read_at = -1, read_n;               /* giả đọc bản tin: đoạn thứ mấy trên bao nhiêu */
static uint32_t read_started;

/* ---- dữ liệu mẫu ---- */

static void count_down(int left, int total, const char *text)
{
    int i = countdown_start(total, text);
    if (i >= 0) countdown_pass(i, total - left);
}

/* n việc sắp tới tính từ bây giờ; một việc thì lấy câu dài */
static void demo_reminders(int n)
{
    static const struct { int day, hour, min; const char *text; } WORK[] = {
        { 0, 18, 0, "Uống thuốc" }, { 0, 20, 30, "Gọi cho mẹ" }, { 0, 23, 30, "Khóa cửa" }, { 1, 7, 0, "Mang ô đi làm" },
        { 3, 14, 0, "Họp phụ huynh" }, { 4, 9, 0, "Đóng tiền điện" }, { 5, 19, 0, "Sinh nhật Lan" }, { 7, 22, 30, "Khóa van nước" },
    };
    time_t now = time(NULL);
    struct tm today;
    localtime_r(&now, &today);
    for (unsigned i = 0; i < sizeof(WORK) / sizeof(WORK[0]) && reminder_count < n; i++) {
        struct tm tm = today;
        tm.tm_mday += WORK[i].day;
        tm.tm_hour = WORK[i].hour;
        tm.tm_min = WORK[i].min;
        tm.tm_sec = 0;
        time_t at = mktime(&tm);
        if (at <= now || (i == 2 && today.tm_hour < 21)) continue;    /* việc khuya chỉ hiện khi xem bản đêm */
        reminder_add(at, i == 0 ? EVERY_DAY : i == 3 ? 31 : 0, false, n == 1 ? "Gọi cho mẹ hỏi chuyến xe về quê cuối tuần này" : WORK[i].text);
    }
}

/* left việc chưa xong và done việc đã xong; một việc thì lấy câu dài */
static void demo_todos(int left, int done)
{
    static const char *const WORK[] = { "Mua sữa", "Đóng tiền điện", "Gửi xe đi rửa", "Đặt vé về quê", "Thay lõi lọc nước", "Trả sách thư viện", "Tưới cây ban công" };
    static const char *const DONE[] = { "Cắt tóc", "Lau bếp", "Gấp quần áo", "Mua pin đồng hồ", "Giặt rèm", "Gọi thợ sửa ống nước", "Đổ rác" };
    for (int i = 0; i < done && i < 7; i++) todo_finish(todo_add(DONE[i]));
    for (int i = 0; i < left && i < 7; i++) todo_add(left == 1 ? "Mua sữa, trứng, bánh mì và ít trái cây cho bữa sáng cả tuần" : WORK[i]);
}

/* ---- các phiên thoại diễn sẵn: việc làm khi bắt đầu trả lời ---- */

static void do_weather(void)
{
    home_data.forecast.temp = 22;
    home_data.forecast.sky = SKY_RAIN;
    lv_strcpy(home_data.forecast.day, "Ngày mai");
    lv_strcpy(home_data.forecast.text, "Sáng mưa nhỏ, trưa tạnh");
    answer_forecast();
}

static void do_timer(void) { count_down(600, 600, "Luộc trứng"); answer_level("10:00", "Luộc trứng", 0x23785d, 0, 100); }

static void do_volume(void)
{
    char pct[8];
    int from = speaker_volume(), to = from >= 100 ? 30 : LV_MIN(from + 15, 100);
    speaker_set_volume(to, false);
    lv_snprintf(pct, sizeof(pct), "%d%%", to);
    answer_level(pct, "Âm lượng", 0x2468a6, from, to);
}

static void do_next_song(void) { demo_music_next(); screen_open(&screen_music); }
static void do_stop_music(void) { demo_music_stop(); home_show(PAGE_HOME); }
static void do_settings(void) { system_open(); }
static void do_wake_off(void) { voice_set_wake(false); }
static void do_wake_on(void) { voice_set_wake(true); }
static void do_home(void) { home_show(PAGE_HOME); }

static const struct { const char *ask, *reply; void (*act)(void); } SCENE[SCENES] = {
    { "Mai trời có mưa không?", "Sáng mai có mưa nhỏ, đến trưa thì tạnh. Bạn nhớ mang theo ô.", do_weather },
    { "Hẹn giờ mười phút luộc trứng", "Được rồi, mười phút nữa mình gọi bạn.", do_timer },
    { "Tăng âm lượng lên", "Mình chỉnh âm lượng rồi nhé.", do_volume },
    { "Mở bài khác đi", "Mình mở bài khác nhé.", do_next_song },
    { "Tắt nhạc", "Mình tắt nhạc rồi.", do_stop_music },
    { "Mở cài đặt", "Đây là phần cài đặt.", do_settings },
    { "Tắt từ đánh thức", "Muốn gọi mình, bạn bấm micro ở góc trên nhé.", do_wake_off },
    { "Bật từ đánh thức", "Từ giờ bạn cứ gọi Alexa.", do_wake_on },
    { "Về màn chính", "Vâng.", do_home },
};

static int words(const char *s)
{
    int n = 1;
    for (; *s; s++) n += *s == ' ';
    return n;
}

static void stop(void)
{
    playing = -1;
    voice_demo_stop();
}

static void read_to(int at)
{
    read_at = at < read_n ? at : -1;
    read_started = lv_tick_get();
    voice_demo_read(read_at);
}

static void tick(lv_timer_t *t)
{
    (void)t;
    if (read_at >= 0 && lv_tick_elaps(read_started) >= READ_MS) read_to(read_at + 1);
    if (playing < 0) return;
    uint32_t ms = lv_tick_elaps(started);
    voice_state_t s = voice_get(NULL, 0);
    if (s == VOICE_LISTENING && ms >= 2000) voice_demo_ask(SCENE[playing].ask);
    else if (s == VOICE_THINKING && ms >= 3100) {
        voice_demo_reply(SCENE[playing].reply);
        SCENE[playing].act();
    } else if (s == VOICE_SPEAKING && ms >= 4600 + CAPTION_WORD_MS * (uint32_t)words(SCENE[playing].reply)) stop();
}

static void demo_event(char what)
{
    static int fault;
    if (what == 'r') { if (reminder_count) reminder_remove(0); alert_reminder("18:00", "Uống thuốc"); }
    if (what == 'd') alert_reminder("18:00", "Gọi cho mẹ hỏi chuyến xe về quê cuối tuần này");
    if (what == 't') count_down(3, 600, "Luộc trứng");
    if (what == 'l' && playing < 0) {
        fault = fault % FAULT_MIC + 1;
        voice_demo_fault((voice_fault_t)fault, fault == FAULT_REFUSED ? "Server chưa sẵn sàng, thử lại sau." : "");
    }
}

static void demo_play(int n)
{
    if (n < 1 || n > SCENES || (playing < 0 && voice_get(NULL, 0) != VOICE_IDLE)) return;
    playing = n - 1;
    next = n % SCENES;
    started = lv_tick_get();
    voice_demo_listen();
}

void demo_key(char key)
{
    if (!enabled) return;
    if (key >= '1' && key <= '9') demo_play(key - '0');
    else demo_event(key);
}

/* ---- phiên thoại giả, đứng sau voice.h ---- */

/* Diễn câu kế tiếp, hoặc dừng câu đang diễn, tin đang đọc. Đang có phiên thật (gọi bằng từ đánh thức) thì để phiên đó lo */
static void tap(void)
{
    if (playing >= 0) stop();
    else if (read_at >= 0) read_to(read_n);
    else if (voice_get(NULL, 0) != VOICE_IDLE) session_driver.tap();
    else demo_play(next + 1);
}

static bool speak(const char *text) { (void)text; return true; }

static bool read_aloud(char (*text)[SPEAK_MAX], int n)
{
    (void)text;
    if (voice_get(NULL, 0) != VOICE_IDLE) return false;
    read_n = n;
    read_to(0);
    return true;
}

static void read_skip(void) { if (read_at >= 0) read_to(read_at + 1); }
static void read_stop(void) { if (read_at >= 0) read_to(read_n); }

static int level(void)
{
    if (playing < 0) return session_driver.level();
    float t = (float)lv_tick_elaps(started);
    return (int)(35 + 60 * fabsf(sinf(t / 170) * sinf(t / 410)));
}

static bool wake;                             /* làm như đang nghe "Alexa": không hiện nút micro */
static bool tap_only(void) { return !wake; }   /* thường thì luôn cần chỗ bấm để diễn */

static const voice_driver_t DRIVER = { .tap = tap, .speak = speak, .read = read_aloud, .read_skip = read_skip, .read_stop = read_stop, .level = level, .tap_only = tap_only };

/* Bốn chủ đề; ảnh là cây cầu qua vịnh, dùng chung cho mọi tin có ảnh */
static void demo_news(void)
{
    static const struct { int topic, minutes; const char *title, *source, *summary; bool photo; } PAPER[] = {
        { 3, 25, "Thông xe cây cầu dây văng nối hai bờ vịnh", "Báo Sáng", "Cầu dài 2,1 km, có làn riêng cho xe đạp, rút thời gian qua vịnh từ 40 phút xuống còn 5 phút. Trong tuần đầu cầu chỉ cho xe dưới 16 chỗ lưu thông.", true },
        { 3, 130, "Học sinh nghỉ Tết bảy ngày, nhiều trường cho mượn sách mang về", "Vịnh Xanh", "Thư viện mở cửa thêm hai buổi trước kỳ nghỉ.", false },
        { 0, 42, "Chip mới cho đồng hồ chỉ cần sạc một lần mỗi tháng", "Trang Kỹ Thuật", "Nhóm nghiên cứu cho biết con chip giảm điện năng lúc nghỉ xuống còn một phần mười, đủ để đồng hồ chạy bốn tuần.", true },
        { 0, 190, "Bộ công cụ mã nguồn mở giúp trường học tự dựng trạm đo thời tiết, chia sẻ số liệu với nhau qua mạng và dự báo mưa cho từng khu phố", "Trang Kỹ Thuật", "", true },
        { 1, 65, "Chợ đầu mối mở thêm ca đêm để kịp hàng Tết", "Báo Sáng", "Lượng rau quả về chợ tăng khoảng một phần ba so với tháng trước.", true },
        { 2, 80, "Hai mươi nước ven biển thống nhất bản đồ chung về các rạn san hô cần bảo vệ", "Tin Thế Giới", "Bản đồ là cơ sở để các nước phối hợp tuần tra.", true },
    };
    static const char *const TOPIC[] = { "Công nghệ & Kỹ thuật", "Tài chính & Kinh tế", "Chính trị & Thế giới", "Thông tin trong nước" };
    static const int ORDER[] = { 3, 0, 1, 2 };
    news_t *n = calloc(1, sizeof(*n));
    uint8_t *px = malloc(NEWS_PHOTO_SIZE);
    time_t now = time(NULL);
    n->fetched = now - 20 * 60;
    for (int t = 0; t < 4; t++) {
        news_topic_t *to = &n->topic[n->count++];
        to->color = ORDER[t];
        lv_strlcpy(to->name, TOPIC[ORDER[t]], sizeof(to->name));
        for (unsigned i = 0; i < sizeof(PAPER) / sizeof(*PAPER); i++) {
            if (PAPER[i].topic != ORDER[t]) continue;
            news_item_t *a = &to->item[to->count++];
            a->id = i + 1;
            a->at = now - PAPER[i].minutes * 60;
            a->found = now;
            a->photo = PAPER[i].photo;
            lv_strlcpy(a->title, PAPER[i].title, sizeof(a->title));
            lv_strlcpy(a->source, PAPER[i].source, sizeof(a->source));
            lv_strlcpy(a->summary, PAPER[i].summary, sizeof(a->summary));
        }
    }
    for (int y = 0; y < NEWS_PHOTO_H; y++) for (int x = 0; x < NEWS_PHOTO_W; x++) {
        int side = abs(x % 270 - 219 % 270), sun = (x - 588) * (x - 588) + (y - 76) * (y - 76);
        uint32_t c = y >= 245 ? 0x2b70ab : y >= 197 && y < 215 ? 0x1a1530 : side < 9 && y > 46 && x > 90 && x < 600 ? 0xc23a3f : sun < 42 * 42 ? 0xfff3e2 : 0x8fd3ff;
        for (int k = 0; k < 3; k++) px[(y * NEWS_PHOTO_W + x) * 3 + k] = (uint8_t)(c >> 8 * k);
    }
    news_demo(n, px);
    news_reload();
    free(px);
    free(n);
}

void demo_init(const char *what)
{
    if (!what) return;
    enabled = true;
    wake = strstr(what, "alexa");
    voice_use(&DRIVER);
    demo_music_init(strstr(what, "nhac"));
    if (strstr(what, "mua")) forecast_demo(19, SKY_RAIN);
    if (strstr(what, "may")) forecast_demo(22, SKY_CLOUDY);
    if (strstr(what, "nang")) forecast_demo(27, SKY_CLEAR);
    speakers_demo(what);
    const char *paper = strstr(what, "tin");
    if (paper) {
        demo_news();
        if (paper[3] == 'x') news_open(paper[4] - '0', paper[5] - '0');
        if (paper[3] == 'n') news_listen();
    }
    if (strstr(what, "viec")) {
        int n = atoi(strstr(what, "viec") + 4);
        demo_reminders(n ? n : 4);
    }
    const char *todos = strstr(what, "canlam");           /* canlam42: còn bốn việc, đã xong hai */
    if (todos) demo_todos(todos[6] - '0', todos[7] - '0');
    const char *timers = strstr(what, "hengio");
    if (timers) {
        count_down(473, 600, "Luộc trứng");
        if (atoi(timers + 6) >= 2) count_down(2111, 2700, "Nướng bánh");
        if (atoi(timers + 6) >= 3) count_down(5026, 5400, "Giặt đồ");
    }
    lv_timer_create(tick, 50, NULL);
    if (strstr(what, "reodai")) demo_event('d');
    else if (strstr(what, "reo")) demo_event('r');
    if (strstr(what, "hetgio")) demo_event('t');
    if (strstr(what, "toigio")) reminder_add(time(NULL) + 3, 0, false, "Uống thuốc");
    if (strstr(what, "baothuc")) reminder_add(time(NULL) + 3, 0, true, "Dậy thôi, trời sáng rồi");
    const char *f = strstr(what, "loi");
    for (int i = f ? atoi(f + 3) : 0; i > 0; i--) demo_event('l');
    const char *scene = strstr(what, "cau");
    if (scene) demo_play(atoi(scene + 3));
}
