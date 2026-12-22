#include "demo.h"
#include "alert.h"
#include "answer.h"
#include "caption.h"
#include "countdown.h"
#include "forecast.h"
#include "home.h"
#include "home_data.h"
#include "reminder.h"
#include "screens.h"
#include "speaker.h"
#include "speakers.h"
#include "voice.h"
#include "voice_demo.h"
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define SCENES 9

static bool enabled;
static const album_t *list;                    /* danh sách đang phát; song: bài thứ mấy trong đó */
static int song, next, playing = -1;
static uint32_t started;

/* ---- dữ liệu mẫu ---- */

static void play_song(int n, int played)
{
    song = n % list->count;
    const song_t *s = &library_song[list->songs[song]];
    home_data.music.on = true;
    home_data.music.color = s->color;
    home_data.music.accent = s->accent;
    home_data.music.start = time(NULL) - played;
    home_data.music.length = s->length;
    home_data.music.paused = 0;
    lv_strlcpy(home_data.music.title, s->title, sizeof(home_data.music.title));
    lv_strlcpy(home_data.music.artist, s->artist, sizeof(home_data.music.artist));
}

/* Xáo trộn: bài bất kỳ khác bài đang phát */
static int next_song(void) { return song + (home_data.music.shuffle ? 1 + rand() % (list->count - 1) : 1); }

static void count_down(int left, int total, const char *text)
{
    int i = countdown_start(total, text);
    if (i >= 0) countdown[i].end -= (int64_t)(total - left) * 1000;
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
        reminder_add(at, i == 0 ? EVERY_DAY : i == 3 ? 31 : 0, n == 1 ? "Gọi cho mẹ hỏi chuyến xe về quê cuối tuần này" : WORK[i].text);
    }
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

static void do_next_song(void) { play_song(song + 1, 0); screen_open(&screen_music); }
static void do_stop_music(void) { home_data.music.on = false; home_show(PAGE_HOME); }
static void do_settings(void) { screen_open(&screen_settings); }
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

static void tick(lv_timer_t *t)
{
    (void)t;
    if (home_data.music.on && !home_data.music.paused && music_played() >= home_data.music.length) play_song(home_data.music.repeat ? song : next_song(), 0);
    if (playing < 0) return;
    uint32_t ms = lv_tick_elaps(started);
    voice_state_t s = voice_get(NULL, 0);
    if (s == VOICE_LISTENING && ms >= 2000) voice_demo_ask(SCENE[playing].ask);
    else if (s == VOICE_THINKING && ms >= 3100) {
        voice_demo_reply(SCENE[playing].reply);
        SCENE[playing].act();
    } else if (s == VOICE_SPEAKING && ms >= 4600 + CAPTION_WORD_MS * (uint32_t)words(SCENE[playing].reply)) stop();
}

void demo_music(music_cmd_t cmd, int at)
{
    if (!enabled || !home_data.music.on) return;
    time_t now = time(NULL);
    switch (cmd) {
    case MUSIC_NEXT: play_song(next_song(), 0); break;
    case MUSIC_PREV: play_song(music_played() > 3 ? song : song + list->count - 1, 0); break;      /* đang giữa bài: nghe lại từ đầu */
    case MUSIC_SHUFFLE: home_data.music.shuffle = !home_data.music.shuffle; break;
    case MUSIC_REPEAT: home_data.music.repeat = !home_data.music.repeat; break;
    case MUSIC_SEEK: home_data.music.start = (home_data.music.paused ? home_data.music.paused : now) - at; break;
    case MUSIC_PAUSE:
        if (home_data.music.paused) home_data.music.start += now - home_data.music.paused;
        home_data.music.paused = home_data.music.paused ? 0 : now;
        break;
    }
}

void demo_play_list(const album_t *l, int at)
{
    if (!enabled) return;
    list = l;
    play_song(at, 0);
}

const album_t *demo_list(int *at)
{
    if (!enabled || !home_data.music.on) return NULL;
    if (at) *at = song;
    return list;
}

void demo_event(char what)
{
    static int fault;
    if (!enabled) return;
    if (what == 'r') { if (reminder_count) reminder_remove(0); alert_reminder("18:00", "Uống thuốc"); }
    if (what == 'd') alert_reminder("18:00", "Gọi cho mẹ hỏi chuyến xe về quê cuối tuần này");
    if (what == 't') count_down(3, 600, "Luộc trứng");
    if (what == 'l' && playing < 0) {
        fault = fault % FAULT_MIC + 1;
        voice_demo_fault((voice_fault_t)fault, fault == FAULT_REFUSED ? "Server chưa sẵn sàng, thử lại sau." : "");
    }
}

void demo_play(int n)
{
    if (!enabled || n < 1 || n > SCENES || (playing < 0 && voice_get(NULL, 0) != VOICE_IDLE)) return;
    playing = n - 1;
    next = n % SCENES;
    started = lv_tick_get();
    voice_demo_listen();
}

bool demo_call(void)
{
    if (!enabled || (playing < 0 && voice_get(NULL, 0) != VOICE_IDLE)) return false;
    if (playing >= 0) stop();
    else demo_play(next + 1);
    return true;
}

bool demo_on(void) { return enabled; }

int demo_level(void)
{
    if (playing < 0) return -1;
    float t = (float)lv_tick_elaps(started);
    return (int)(35 + 60 * fabsf(sinf(t / 170) * sinf(t / 410)));
}

void demo_init(const char *what)
{
    if (!what) return;
    enabled = true;
    list = library_first;
    if (strstr(what, "mua")) forecast_demo(19, SKY_RAIN);
    if (strstr(what, "may")) forecast_demo(22, SKY_CLOUDY);
    if (strstr(what, "nang")) forecast_demo(27, SKY_CLEAR);
    if (strstr(what, "nhac")) play_song(0, 100);
    speakers_demo(what);
    if (strstr(what, "tin")) { home_data.news.on = true; home_data.news.count = 12; }
    if (strstr(what, "viec")) {
        int n = atoi(strstr(what, "viec") + 4);
        demo_reminders(n ? n : 4);
    }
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
    if (strstr(what, "toigio")) reminder_add(time(NULL) + 3, 0, "Uống thuốc");
    if (strstr(what, "baothuc")) {
        int i = reminder_add(time(NULL) + 3, 0, "Dậy thôi, trời sáng rồi");
        reminder_t r = reminder[i];
        r.wake = true;
        reminder_put(i, r);
    }
    const char *f = strstr(what, "loi");
    for (int i = f ? atoi(f + 3) : 0; i > 0; i--) demo_event('l');
    const char *scene = strstr(what, "cau");
    if (scene) demo_play(atoi(scene + 3));
}
