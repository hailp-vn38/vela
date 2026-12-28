#include "device_tools.h"
#include "alert.h"
#include "answer.h"
#include "backlight.h"
#include "cJSON.h"
#include "countdown.h"
#include "lang.h"
#include "lunar.h"
#include "player.h"
#include "quiet.h"
#include "reminder.h"
#include "speaker.h"
#include "todo.h"
#include "utf8.h"
#include "voice.h"
#include "wifi.h"
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define TEXT 512

static bool failed;                           /* tool đang chạy báo lỗi */

static char *say(const char *fmt, ...)
{
    char s[TEXT];
    va_list a;
    va_start(a, fmt);
    vsnprintf(s, sizeof(s), fmt, a);
    va_end(a);
    return strdup(s);
}

#define FAIL(...) (failed = true, say(__VA_ARGS__))

static char *print(cJSON *o)
{
    char *s = cJSON_PrintUnformatted(o);
    cJSON_Delete(o);
    return s;
}

/* ---- tham số ---- */

typedef enum { ARG_NONE, ARG_OK, ARG_BAD } arg_t;

static arg_t int_arg(const cJSON *args, const char *key, int min, int max, int *out)
{
    const cJSON *v = cJSON_GetObjectItemCaseSensitive(args, key);
    if (!v || cJSON_IsNull(v)) return ARG_NONE;
    if (!cJSON_IsNumber(v) || v->valuedouble < min || v->valuedouble > max || v->valuedouble != (int)v->valuedouble) return ARG_BAD;
    *out = (int)v->valuedouble;
    return ARG_OK;
}

static arg_t bool_arg(const cJSON *args, const char *key, bool *out)
{
    const cJSON *v = cJSON_GetObjectItemCaseSensitive(args, key);
    if (!v || cJSON_IsNull(v)) return ARG_NONE;
    *out = cJSON_IsTrue(v);
    return cJSON_IsBool(v) ? ARG_OK : ARG_BAD;
}

static const char *str_arg(const cJSON *args, const char *key)
{
    return cJSON_GetStringValue(cJSON_GetObjectItemCaseSensitive(args, key));
}

static int clamp(int v, int lo, int hi) { return v < lo ? lo : v > hi ? hi : v; }

/* Mức mới từ `key` (đặt thẳng) hoặc delta (thêm bớt so với now, chạm biên thì dừng). Câu báo lỗi, hoặc NULL */
static char *level_arg(const cJSON *args, const char *key, int min, int now, int *to)
{
    int delta = 0;
    arg_t exact = int_arg(args, key, min, 100, to), change = int_arg(args, "delta", -100, 100, &delta);
    if (exact == ARG_BAD) return FAIL("%s phải là số nguyên từ %d đến 100.", key, min);
    if (change == ARG_BAD) return FAIL("delta phải là số nguyên từ -100 đến 100.");
    if (exact == change) return FAIL("Cần đúng một trong hai: %s hoặc delta.", key);
    if (change == ARG_OK) *to = clamp(now + delta, min, 100);
    return NULL;
}

/* ---- âm thanh, màn hình ---- */

static char *set_volume(const cJSON *args)
{
    int from = speaker_volume(), to = 0;
    char pct[8], *err = level_arg(args, "volume", 0, from, &to);
    if (err) return err;
    speaker_set_volume(to, true);
    snprintf(pct, sizeof(pct), "%d%%", to);
    answer_level(pct, "Âm lượng", 0x2468a6, from, to);
    return say("Âm lượng %d%%.", to);
}

static char *set_brightness(const cJSON *args)
{
    int from = backlight_get(), to = 0;
    char pct[8], *err = level_arg(args, "brightness", BACKLIGHT_MIN, from, &to);
    if (err) return err;
    backlight_set(to, true);
    snprintf(pct, sizeof(pct), "%d%%", to);
    answer_level(pct, "Độ sáng", 0x9a6414, from, to);
    return say("Độ sáng %d%%.", to);
}

/* Các màn trợ lý được mở; id có trong bảng của device_panel.c */
static const struct { const char *id, *name; } SCREEN[] = {
    { "home", "màn chính" }, { "apps", "màn ứng dụng" }, { "pins", "màn ghim" }, { "weather", "màn thời tiết" }, { "timer", "màn hẹn giờ" },
    { "calendar", "màn lịch" }, { "reminder", "màn lời nhắc" }, { "todo", "màn việc cần làm" }, { "music", "màn nhạc" }, { "news", "màn tin tức" }, { "settings", "màn cài đặt" } };
#define SCREENS (sizeof(SCREEN) / sizeof(*SCREEN))

static void add_screens(cJSON *schema)
{
    cJSON *list = cJSON_AddArrayToObject(schema, "enum");
    for (size_t i = 0; i < SCREENS; i++) cJSON_AddItemToArray(list, cJSON_CreateString(SCREEN[i].id));
}

static char *open_screen(const cJSON *args)
{
    const char *id = str_arg(args, "screen");
    char list[128] = "";
    for (size_t i = 0; i < SCREENS; i++) {
        utf8_append(list, sizeof(list), i ? ", " : "");
        utf8_append(list, sizeof(list), SCREEN[i].id);
        if (!id || strcmp(id, SCREEN[i].id)) continue;
        panel_open(id);
        return say("Đã mở %s.", SCREEN[i].name);
    }
    return FAIL("screen phải là một trong: %s.", list);
}

static char *sleep_screen(const cJSON *args)
{
    (void)args;
    panel_sleep();
    return say("Màn hình sẽ nghỉ khi cuộc trò chuyện kết thúc.");
}

static char *set_wake_word(const cJSON *args)
{
    bool on = false;
    if (bool_arg(args, "enabled", &on) != ARG_OK) return FAIL("enabled phải là true hoặc false.");
    voice_set_wake(on);
    return say(on ? "Đã bật từ đánh thức." : "Đã tắt từ đánh thức. Muốn gọi thì chạm nút micro trên màn hình.");
}

static char *set_quiet(const cJSON *args)
{
    bool on = false;
    int minutes = 0;
    time_t now = time(NULL);
    if (bool_arg(args, "enabled", &on) != ARG_OK) return FAIL("enabled phải là true hoặc false.");
    if (int_arg(args, "minutes", 1, 1440, &minutes) == ARG_BAD) return FAIL("minutes phải là số nguyên từ 1 đến 1440.");
    if (!quiet_set(on, minutes, now)) return FAIL("Panel chưa có giờ đúng, cần nối mạng để lấy giờ.");
    if (!on) return say("Đã tắt không làm phiền.");
    char at[8];
    reminder_clock(quiet_end(now), at, sizeof(at));
    return say("Đã bật không làm phiền đến %s. Lời nhắc sẽ không kêu; báo thức và hẹn giờ vẫn reo.", at);
}

/* ---- nhạc ---- */

#define MUSIC_WAIT_S 8                        /* server bỏ một lần gọi tool sau thời gian dài hơn thế này */

/* Tool phải đợi mạng: trả NULL, rồi device_tools_poll() gọi hàm này tới khi có câu trả lời */
static char *(*waiting)(bool late);
static struct timespec wait_from;
static char music_query[96];

static char *wait_for(char *(*poll)(bool late))
{
    waiting = poll;
    clock_gettime(CLOCK_MONOTONIC, &wait_from);
    return NULL;
}

static bool music_query_arg(const cJSON *args)
{
    const char *given = str_arg(args, "query");
    music_query[0] = 0;
    if (given) utf8_append(music_query, sizeof(music_query), given);
    return music_query[strspn(music_query, " ")];
}

static char *music_found(bool late)
{
    track_t t[PLAYER_FOUND];
    char length[16];
    int n = player_found(FIND_PANEL, t);
    if (n == -1 && !late) return NULL;
    if (n < 0) return FAIL("Chưa tìm được nhạc, kiểm tra kết nối mạng.");
    if (!n) return FAIL("Không tìm thấy bài nào cho \"%s\".", music_query);
    cJSON *o = cJSON_CreateObject(), *list = cJSON_AddArrayToObject(o, "songs");
    for (int i = 0; i < n; i++) {
        cJSON *s = cJSON_CreateObject();
        cJSON_AddNumberToObject(s, "number", i + 1);
        cJSON_AddStringToObject(s, "title", t[i].title);
        cJSON_AddStringToObject(s, "artist", t[i].artist);
        snprintf(length, sizeof(length), "%d:%02d", t[i].seconds / 60, t[i].seconds % 60);
        if (t[i].seconds) cJSON_AddStringToObject(s, "length", length);
        cJSON_AddItemToArray(list, s);
    }
    return print(o);
}

static char *search_music(const cJSON *args)
{
    if (!music_query_arg(args)) return FAIL("Cần query: tên bài, ca sĩ hoặc loại nhạc.");
    player_search(FIND_PANEL, music_query);
    panel_music_found();
    return wait_for(music_found);
}

static char *music_chosen(bool late)
{
    player_t p;
    player_get(&p);
    if (p.error[0]) return FAIL("%s.", p.error);
    if (!p.on) return FAIL("Nhạc vừa bị tắt trên màn hình.");
    if (p.track.id[0]) return say("Sẽ phát \"%s\" của %s khi cuộc trò chuyện kết thúc.", p.track.title, p.track.artist);
    return late ? say("Vẫn đang tìm \"%s\". Tìm được thì sẽ phát khi cuộc trò chuyện kết thúc.", music_query) : NULL;
}

static char *play_music(const cJSON *args)
{
    track_t t[PLAYER_FOUND];
    int number = 0;
    arg_t a = int_arg(args, "number", 1, PLAYER_FOUND, &number);
    if (a != ARG_NONE) {
        int n = player_found(FIND_PANEL, t);
        if (n <= 0) return FAIL("Chưa có kết quả tìm nào. Dùng self.music.search trước, hoặc truyền query.");
        if (a == ARG_BAD || number > n) return FAIL("number phải từ 1 đến %d.", n);
        player_play(&t[number - 1]);
        panel_music();
        return music_chosen(true);
    }
    if (!music_query_arg(args)) return FAIL("Cần query (tên bài, ca sĩ hoặc loại nhạc) hoặc number.");
    player_play_query(music_query);
    panel_music();
    return wait_for(music_chosen);
}

static char *control_music(const cJSON *args)
{
    const char *action = str_arg(args, "action");
    player_t p;
    player_get(&p);
    if (!action) action = "";
    bool resume = !strcmp(action, "resume"), next = !strcmp(action, "next"), previous = !strcmp(action, "previous");
    if (!resume && !next && !previous && strcmp(action, "pause") && strcmp(action, "stop")) return FAIL("action phải là một trong: pause, resume, next, previous, stop.");
    if (!p.on) return FAIL("Không có bài nào đang mở. Dùng self.music.play để mở nhạc.");
    if (next || previous) player_skip(next ? 1 : -1);
    else if (!strcmp(action, "stop")) player_stop();
    else player_pause(!resume);
    if (next) return say("Đã chuyển bài.");
    if (previous) return say("Đã lùi bài.");
    return say(resume ? "Nhạc sẽ phát tiếp khi cuộc trò chuyện kết thúc." : !strcmp(action, "stop") ? "Đã tắt nhạc." : "Đã tạm dừng nhạc.");
}

/* Nối vào câu trả lời khi thay đổi chỉ nằm trong bộ nhớ */
static const char *unsaved(void) { return reminder_saved ? "" : " Nhưng chưa lưu được, khởi động lại panel sẽ mất thay đổi này."; }

/* ---- hẹn giờ ---- */

static void add_timers(char *out, size_t cap)
{
    char left[16], one[128];
    for (int i = 0, n = 0; i < COUNTDOWNS; i++) {
        if (!countdown[i].on) continue;
        countdown_text(i, left, sizeof(left));
        snprintf(one, sizeof(one), "%s%d \"%s\" còn %s%s", n++ ? ", " : "", i + 1, countdown[i].text, left, countdown[i].held ? " (đang dừng)" : "");
        utf8_append(out, cap, one);
    }
}

/* Hẹn giờ mà lệnh nói tới; -1 thì *err là câu báo lỗi */
static int pick_timer(const cJSON *args, char **err)
{
    char list[TEXT - 64] = "";
    int id = 0;
    arg_t a = int_arg(args, "id", 1, COUNTDOWNS, &id);
    add_timers(list, sizeof(list));
    if (a == ARG_BAD) *err = FAIL("id phải là số nguyên từ 1 đến %d.", COUNTDOWNS);
    else if (!countdown_count()) *err = FAIL("Không có hẹn giờ nào đang đếm.");
    else if (a == ARG_NONE && countdown_count() > 1) *err = FAIL("Có %d hẹn giờ, cần id: %s.", countdown_count(), list);
    else if (a == ARG_NONE) return countdown_next();
    else if (!countdown[id - 1].on) *err = FAIL("Không có hẹn giờ %d. Đang có: %s.", id, list);
    else return id - 1;
    return -1;
}

static char *describe_timer(int i)
{
    char left[16];
    countdown_text(i, left, sizeof(left));
    return say("Hẹn giờ %d \"%s\" %s %s.", i + 1, countdown[i].text, countdown[i].held ? "đang dừng, còn" : "còn", left);
}

static void show_timer(int i, int from)
{
    char left[16];
    int s = countdown_left(i);
    if (s < 3600) countdown_text(i, left, sizeof(left));
    else snprintf(left, sizeof(left), "%dh%02d", s / 3600, s / 60 % 60);      /* "1:23:45" tràn màn ở cỡ chữ này */
    answer_level(left, countdown[i].text, 0x23785d, from, s * 100 / countdown[i].total);
}

static char *start_timer(const cJSON *args)
{
    char name[sizeof(countdown[0].text)] = "", list[TEXT - 64] = "";
    const char *given = str_arg(args, "name");
    int seconds = 0;
    if (int_arg(args, "seconds", 1, COUNTDOWN_MAX, &seconds) != ARG_OK) return FAIL("seconds phải là số nguyên từ 1 đến %d (3 giờ).", COUNTDOWN_MAX);
    utf8_append(name, sizeof(name), given && given[0] ? given : tr("Hẹn giờ"));
    for (char *c = name; *c; c++) if ((unsigned char)*c < ' ') *c = ' ';
    int i = countdown_start(seconds, name);
    if (i < 0) {
        add_timers(list, sizeof(list));
        return FAIL("Đã đủ %d hẹn giờ: %s.", COUNTDOWNS, list);
    }
    show_timer(i, 0);
    return describe_timer(i);
}

static char *update_timer(const cJSON *args)
{
    char *err = NULL;
    int add = 0;
    bool paused = false;
    arg_t a = int_arg(args, "add_seconds", -COUNTDOWN_MAX, COUNTDOWN_MAX, &add), p = bool_arg(args, "paused", &paused);
    if (a == ARG_BAD || p == ARG_BAD) return FAIL("add_seconds phải là số nguyên, paused phải là true hoặc false.");
    if (a == ARG_NONE && p == ARG_NONE) return FAIL("Cần add_seconds hoặc paused.");
    int i = pick_timer(args, &err);
    if (i < 0) return err;
    int left = countdown_left(i), from = left * 100 / countdown[i].total;
    if (a == ARG_OK && (left + add < 1 || left + add > COUNTDOWN_MAX)) return FAIL("Hẹn giờ còn %d giây, chỉ đổi được trong khoảng 1 giây đến 3 giờ.", left);
    if (a == ARG_OK) countdown_set(i, left + add);
    if (p == ARG_OK && paused != (countdown[i].held != 0)) countdown_hold(i);
    show_timer(i, from);
    return describe_timer(i);
}

static char *cancel_timer(const cJSON *args)
{
    char *err = NULL;
    bool all = false;
    if (bool_arg(args, "all", &all) == ARG_BAD) return FAIL("all phải là true hoặc false.");
    int n = countdown_count();
    if (all && n) {
        for (int i = 0; i < COUNTDOWNS; i++) countdown_cancel(i);
        return say("Đã hủy %d hẹn giờ.", n);
    }
    int i = pick_timer(args, &err);
    if (i < 0) return err;
    countdown_cancel(i);
    return say("Đã hủy hẹn giờ %d \"%s\".", i + 1, countdown[i].text);
}

static char *dismiss_alert(const cJSON *args)
{
    const char *at, *text;
    char name[256] = "";
    bool count;
    int minutes = 0;
    arg_t later = int_arg(args, "snooze_minutes", 1, COUNTDOWN_MAX / 60, &minutes);
    if (later == ARG_BAD) return FAIL("snooze_minutes phải là số nguyên từ 1 đến %d.", COUNTDOWN_MAX / 60);
    if (!alert_active()) return FAIL("Không có chuông nào đang hiện.");
    alert_get(&at, &text, &count);
    utf8_append(name, sizeof(name), text);
    if (later == ARG_OK) {
        if (!alert_snooze(minutes)) return FAIL("Đã đủ %d hẹn giờ, chưa hẹn lại được. Chuông vẫn đang hiện.", COUNTDOWNS);
        return say("Sẽ nhắc lại \"%s\" sau %d phút.%s", name, minutes, unsaved());
    }
    alert_close();
    return say("Đã tắt chuông \"%s\".%s", name, alert_active() ? " Còn chuông khác chưa xem." : "");
}

/* ---- lời nhắc ---- */

static const char *const WEEKDAY[] = { "Thứ hai", "Thứ ba", "Thứ tư", "Thứ năm", "Thứ sáu", "Thứ bảy", "Chủ nhật" };

static int today(void)
{
    time_t t = time(NULL);
    struct tm tm;
    localtime_r(&t, &tm);
    return tm.tm_year + 1900 < 2024 ? 0 : day_number(tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday);     /* 0: chưa có giờ thật */
}

static int day_of(time_t t)
{
    struct tm tm;
    localtime_r(&t, &tm);
    return day_number(tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday);
}

static char *parse_day(const char *s, int *day)
{
    int y, m, d, used = 0;
    if (sscanf(s, "%4d-%2d-%2d%n", &y, &m, &d, &used) != 3 || s[used] || y < 1901 || y > 2099 || m < 1 || m > 12 || d < 1) return FAIL("date phải có dạng YYYY-MM-DD, từ năm 1901 đến 2099.");
    *day = day_number(y, m, d);
    if (day_solar(*day).d != d) return FAIL("Không có ngày %d/%d/%d.", d, m, y);
    return NULL;
}

static int weekday(const char *s)             /* 0 = thứ hai; -1 = không phải tên thứ */
{
    static const char *const NAME[7] = { "mon", "tue", "wed", "thu", "fri", "sat", "sun" };
    for (int i = 0; i < 7; i++) if (!strcmp(s, NAME[i])) return i;
    return -1;
}

/* "none", "daily", "weekdays" hoặc "mon,thu"; -1 = sai */
static int parse_repeat(const char *s)
{
    int days = 0;
    if (!strcmp(s, "none")) return 0;
    if (!strcmp(s, "daily")) return EVERY_DAY;
    if (!strcmp(s, "weekdays")) return 31;
    for (;; s++) {
        char name[4] = "";
        while (*s == ' ') s++;
        snprintf(name, sizeof(name), "%s", s);
        int d = weekday(name);
        if (d < 0) return -1;
        days |= 1 << d;
        for (s += 3; *s == ' '; s++);
        if (!*s) return days;
        if (*s != ',') return -1;
    }
}

static time_t time_on(int day, int clock)
{
    date_t d = day_solar(day);
    struct tm tm = { .tm_year = d.y - 1900, .tm_mon = d.m - 1, .tm_mday = d.d, .tm_hour = clock / 60, .tm_min = clock % 60, .tm_isdst = -1 };
    return mktime(&tm);
}

/* Đặt giờ cho r theo in_minutes, time, date, repeat. fresh: r mới, chưa có giờ. Trả câu báo lỗi, hoặc NULL */
static char *when_arg(const cJSON *args, reminder_t *r, bool fresh)
{
    const char *clock = str_arg(args, "time"), *date = str_arg(args, "date"), *repeat = str_arg(args, "repeat");
    int now_day = today(), day, minutes = 0, h, m, used = 0;
    time_t now = time(NULL);
    arg_t in = int_arg(args, "in_minutes", 1, 527040, &minutes);
    if (!now_day) return FAIL("Panel chưa có giờ đúng nên chưa đặt được lời nhắc. Cần nối mạng để lấy giờ.");
    if (in == ARG_BAD) return FAIL("in_minutes phải là số nguyên từ 1 đến 527040.");
    if (in == ARG_OK) {
        if (clock || date || repeat) return FAIL("in_minutes không đi cùng time, date hoặc repeat.");
        r->at = now + minutes * 60;
        return NULL;                          /* lời nhắc lặp lại: chỉ dời lần tới */
    }
    if (!clock && !date && !repeat) return fresh ? FAIL("Cần in_minutes hoặc time.") : NULL;
    if (fresh && !clock) return FAIL("Cần time, dạng HH:MM. Hỏi người dùng mấy giờ.");
    if (clock) {
        if (sscanf(clock, "%2d:%2d%n", &h, &m, &used) != 2 || clock[used] || h < 0 || h > 23 || m < 0 || m > 59) return FAIL("time phải có dạng HH:MM, từ 00:00 đến 23:59.");
    } else {
        struct tm tm;                         /* chỉ đổi ngày: giữ giờ đang hẹn, cả khi đã lùi */
        localtime_r(&r->at, &tm);
        h = tm.tm_hour;
        m = tm.tm_min;
        if (r->days) { h = r->clock / 60; m = r->clock % 60; }
    }
    if (repeat && (r->days = parse_repeat(repeat)) < 0) return FAIL("repeat phải là none, daily, weekdays, hoặc các thứ như mon,thu.");
    r->clock = h * 60 + m;
    if (r->days) {
        if (date) return FAIL("Lời nhắc lặp lại không dùng date, chỉ dùng time và repeat.");
        r->at = reminder_after(r, now);
        return NULL;
    }
    int wd = date ? weekday(date) : -1;
    if (!date) day = fresh || r->at <= now ? now_day : day_of(r->at);
    else if (!strcmp(date, "today")) day = now_day;
    else if (!strcmp(date, "tomorrow")) day = now_day + 1;
    else if (wd >= 0) day = now_day + (wd - now_day % 7 + 7) % 7;
    else {
        char *err = parse_day(date, &day);
        if (err) return err;
    }
    r->at = time_on(day, r->clock);
    if (r->at <= now && day == now_day && (!date || wd >= 0)) r->at = time_on(day + (wd >= 0 ? 7 : 1), r->clock);
    if (r->at <= now) return FAIL("Giờ đó đã qua. Hỏi lại người dùng muốn nhắc lúc nào.");
    return NULL;
}

/* "Thứ tư, 23/12/2026 lúc 07:00, hằng ngày" */
static void reminder_time(const reminder_t *r, char *out, size_t cap)
{
    char clock[8], every[32];
    int day = day_of(r->at);
    date_t d = day_solar(day);
    reminder_clock(r->at, clock, sizeof(clock));
    reminder_repeat(r->days, every, sizeof(every));
    snprintf(out, cap, "%s, %d/%d/%d lúc %s%s%s", WEEKDAY[day % 7], d.d, d.m, d.y, clock, every[0] ? ", lặp lại " : "", every);
}

static char *describe_reminder(int i)
{
    char when[96];
    reminder_time(&reminder[i], when, sizeof(when));
    const char *mute = !reminder[i].wake && quiet_at(reminder[i].at) ? " Lúc đó đang không làm phiền nên chỉ hiện, không kêu chuông." : "";
    return say("%s %d \"%s\": %s.%s%s", reminder[i].wake ? "Báo thức" : "Lời nhắc", reminder[i].id, reminder[i].text, when, mute, unsaved());
}

/* Bỏ ký tự điều khiển; false = rỗng */
static bool text_arg(const cJSON *args, char *out, size_t cap)
{
    const char *given = str_arg(args, "text");
    out[0] = 0;
    if (given) utf8_append(out, cap, given);
    for (char *c = out; *c; c++) if ((unsigned char)*c < ' ') *c = ' ';
    return out[strspn(out, " ")];
}

/* Lời nhắc mà lệnh nói tới; -1 thì *err là câu báo lỗi */
static int pick_reminder(const cJSON *args, char **err)
{
    int id = 0, i = -1, n = 0;
    arg_t a = int_arg(args, "id", 1, 1000000000, &id);
    if (a == ARG_BAD) *err = FAIL("id phải là số nguyên.");
    else if (a == ARG_OK) {
        i = reminder_find(id);
        if (i >= 0 && reminder[i].gone) i = -1;
        if (i < 0) *err = FAIL("Không có lời nhắc %d. Gọi self.reminder.list để xem id.", id);
    } else {
        for (int k = 0; k < reminder_count; k++) if (!reminder[k].gone) { i = k; n++; }
        if (!n) *err = FAIL("Panel chưa có lời nhắc nào.");
        else if (n > 1) { *err = FAIL("Có %d lời nhắc, cần id. Gọi self.reminder.list để xem.", n); i = -1; }
    }
    return i;
}

static char *create_reminder(const cJSON *args)
{
    reminder_t r = { 0 };
    if (!text_arg(args, r.text, sizeof(r.text))) return FAIL("Cần text: nhắc việc gì.");
    if (bool_arg(args, "wake_up", &r.wake) == ARG_BAD) return FAIL("wake_up phải là true hoặc false.");
    char *err = when_arg(args, &r, true);
    if (err) return err;
    int i = reminder_add(r.at, r.days, r.wake, r.text);
    if (i < 0) return FAIL("Đã đủ %d lời nhắc, phải bỏ bớt trước.", REMINDERS);
    if (!reminder_saved) {
        reminder_remove(i);
        return FAIL("Panel không lưu được lời nhắc, chưa đặt.");
    }
    return describe_reminder(i);
}

static char *list_reminders(const cJSON *args)
{
    (void)args;
    char s[96];
    cJSON *o = cJSON_CreateObject(), *list;
    if (today()) {
        time_t now = time(NULL);
        reminder_t clock = { .at = now };
        reminder_time(&clock, s, sizeof(s));
        cJSON_AddStringToObject(o, "now", s);
    }
    list = cJSON_AddArrayToObject(o, "reminders");
    for (int i = 0; i < reminder_count; i++) {
        if (reminder[i].gone) continue;
        cJSON *t = cJSON_CreateObject();
        reminder_time(&reminder[i], s, sizeof(s));
        cJSON_AddNumberToObject(t, "id", reminder[i].id);
        cJSON_AddStringToObject(t, "text", reminder[i].text);
        cJSON_AddStringToObject(t, "when", s);
        if (reminder[i].wake) cJSON_AddTrueToObject(t, "wake_up");
        if (reminder[i].ringing) cJSON_AddTrueToObject(t, "ringing");
        cJSON_AddItemToArray(list, t);
    }
    return print(o);
}

static char *update_reminder(const cJSON *args)
{
    char *err = NULL, text[REMINDER_TEXT];
    int i = pick_reminder(args, &err);
    if (i < 0) return err;
    reminder_t r = reminder[i];
    bool renamed = text_arg(args, text, sizeof(text));
    if (bool_arg(args, "wake_up", &r.wake) == ARG_BAD) return FAIL("wake_up phải là true hoặc false.");
    if ((err = when_arg(args, &r, false))) return err;
    if (renamed) strcpy(r.text, text);
    if (!renamed && r.wake == reminder[i].wake && r.at == reminder[i].at && r.days == reminder[i].days && r.clock == reminder[i].clock) return FAIL("Cần text, in_minutes, time, date, repeat hoặc wake_up khác với hiện tại.");
    if (r.at > time(NULL)) r.ringing = false;
    return describe_reminder(reminder_put(i, r));
}

static char *cancel_reminder(const cJSON *args)
{
    char *err = NULL, text[REMINDER_TEXT];
    bool all = false, once = false;
    int n = 0;
    if (bool_arg(args, "all", &all) == ARG_BAD || bool_arg(args, "next_only", &once) == ARG_BAD) return FAIL("all, next_only phải là true hoặc false.");
    if (all && once) return FAIL("Chỉ dùng một trong hai: all hoặc next_only.");
    if (all) {
        for (int i = reminder_count - 1; i >= 0; i--) {
            n += !reminder[i].gone;
            reminder_remove(i);
        }
        return n ? say("Đã bỏ %d lời nhắc.%s", n, unsaved()) : FAIL("Panel chưa có lời nhắc nào.");
    }
    int i = pick_reminder(args, &err);
    if (i < 0) return err;
    if (once && !reminder[i].days) return FAIL("Lời nhắc này chỉ nhắc một lần. Muốn bỏ thì gọi lại không có next_only.");
    if (once) return describe_reminder(reminder_skip(i));
    strcpy(text, reminder[i].text);
    reminder_remove(i);
    return say("Đã bỏ lời nhắc \"%s\".%s", text, unsaved());
}

/* ---- việc cần làm ---- */

static const char *todo_unsaved(void) { return todo_saved ? "" : " Nhưng chưa lưu được, khởi động lại panel sẽ mất thay đổi này."; }

/* Việc mà lệnh nói tới, trong khoảng [from, to) của danh sách; -1 thì *err là câu báo lỗi */
static int pick_todo(const cJSON *args, int from, int to, char **err)
{
    int id = 0, i;
    arg_t a = int_arg(args, "id", 1, 1000000000, &id);
    if (a == ARG_BAD) *err = FAIL("id phải là số nguyên.");
    else if (from == to) *err = FAIL("Không có việc nào như vậy trong danh sách.");
    else if (a == ARG_NONE && to - from > 1) *err = FAIL("Có %d việc, cần id. Gọi self.todo.list để xem.", to - from);
    else if (a == ARG_NONE) return from;
    else if ((i = todo_find(id)) >= from && i < to) return i;
    else *err = FAIL("Không có việc %d. Gọi self.todo.list để xem id.", id);
    return -1;
}

/* Việc vừa chạm xong trên màn thì với trợ lý là đã xong. Trả false nếu all sai kiểu */
static bool todo_begin(const cJSON *args, bool *all)
{
    for (int i = todo_open - 1; i >= 0; i--) if (todo[i].ticked) todo_finish(i);
    todo_tidy();
    return bool_arg(args, "all", all) != ARG_BAD;
}

static char *add_todo(const cJSON *args)
{
    char text[TODO_TEXT];
    if (!text_arg(args, text, sizeof(text))) return FAIL("Cần text: việc gì.");
    int i = todo_add(text);
    if (i < 0) return FAIL("Đã đủ %d việc, phải làm xong hoặc bỏ bớt trước.", TODOS);
    if (!todo_saved) {
        todo_remove(i);
        return FAIL("Panel không lưu được, chưa thêm việc.");
    }
    return say("Đã thêm việc %d \"%s\". Còn %d việc.", todo[i].id, todo[i].text, todo_left());
}

static void add_todos(cJSON *o, const char *key, int from, int to)
{
    cJSON *list = cJSON_AddArrayToObject(o, key);
    for (int i = from; i < to; i++) {
        cJSON *t = cJSON_CreateObject();
        cJSON_AddNumberToObject(t, "id", todo[i].id);
        cJSON_AddStringToObject(t, "text", todo[i].text);
        cJSON_AddItemToArray(list, t);
    }
}

static char *list_todos(const cJSON *args)
{
    bool all;
    todo_begin(args, &all);
    cJSON *o = cJSON_CreateObject();
    add_todos(o, "to_do", 0, todo_open);
    add_todos(o, "done_today", todo_open, todo_count);
    return print(o);
}

static char *complete_todo(const cJSON *args)
{
    char *err = NULL;
    bool all = false, done = true;
    if (!todo_begin(args, &all) || bool_arg(args, "done", &done) == ARG_BAD) return FAIL("all, done phải là true hoặc false.");
    if (all && done && todo_open) {
        int n = todo_open;
        while (todo_open) todo_finish(0);
        return say("Đã xong cả %d việc.%s", n, todo_unsaved());
    }
    int i = done ? pick_todo(args, 0, todo_open, &err) : pick_todo(args, todo_open, todo_count, &err);
    if (i < 0) return err;
    char text[TODO_TEXT];
    strcpy(text, todo[i].text);
    if (done) todo_finish(i);
    else todo_redo(i);
    return say(done ? "Đã xong \"%s\". Còn %d việc.%s" : "Đã đưa \"%s\" về việc cần làm. Còn %d việc.%s", text, todo_left(), todo_unsaved());
}

static char *remove_todo(const cJSON *args)
{
    char *err = NULL, text[TODO_TEXT];
    bool all = false;
    if (!todo_begin(args, &all)) return FAIL("all phải là true hoặc false.");
    if (all && todo_open) {
        int n = todo_open;
        while (todo_open) todo_remove(0);
        return say("Đã bỏ %d việc.%s", n, todo_unsaved());
    }
    int i = pick_todo(args, 0, todo_open, &err);
    if (i < 0) return err;
    strcpy(text, todo[i].text);
    todo_remove(i);
    return say("Đã bỏ việc \"%s\". Còn %d việc.%s", text, todo_left(), todo_unsaved());
}

/* ---- trạng thái ---- */

static char *get_status(const cJSON *args)
{
    (void)args;
    int dbm = 0;
    cJSON *o = cJSON_CreateObject();
    cJSON_AddNumberToObject(o, "volume", speaker_volume());
    cJSON_AddNumberToObject(o, "brightness", backlight_get());
    cJSON_AddBoolToObject(o, "wake_word", voice_wake_enabled());
    cJSON_AddBoolToObject(o, "do_not_disturb", quiet_on());
    cJSON *wifi = cJSON_AddObjectToObject(o, "wifi");         /* không trả tên mạng: kết quả tool được gửi tới nhà cung cấp LLM */
    bool on = wifi_link(NULL, 0, &dbm);
    cJSON_AddBoolToObject(wifi, "connected", on);
    if (on) cJSON_AddStringToObject(wifi, "signal", dbm >= -60 ? "strong" : dbm >= -70 ? "medium" : "weak");
    cJSON_AddStringToObject(o, "screen", panel_screen());
    player_t p;
    player_get(&p);
    if (p.on) {
        cJSON *m = cJSON_AddObjectToObject(o, "music");
        cJSON_AddStringToObject(m, "title", p.track.title);
        cJSON_AddStringToObject(m, "artist", p.track.artist);
        cJSON_AddBoolToObject(m, "paused", p.paused);
        if (p.error[0]) cJSON_AddStringToObject(m, "problem", p.error);
    } else cJSON_AddNullToObject(o, "music");
    cJSON *list = cJSON_AddArrayToObject(o, "timers");
    for (int i = 0; i < COUNTDOWNS; i++) {
        if (!countdown[i].on) continue;
        cJSON *t = cJSON_CreateObject();
        cJSON_AddNumberToObject(t, "id", i + 1);
        cJSON_AddStringToObject(t, "name", countdown[i].text);
        cJSON_AddNumberToObject(t, "left_seconds", countdown_left(i));
        cJSON_AddBoolToObject(t, "paused", countdown[i].held != 0);
        cJSON_AddItemToArray(list, t);
    }
    if (alert_active()) {
        const char *at, *text;
        bool count;
        alert_get(&at, &text, &count);
        cJSON *a = cJSON_AddObjectToObject(o, "alert");
        cJSON_AddStringToObject(a, "kind", count ? "timer" : "reminder");
        cJSON_AddStringToObject(a, "at", at);
        cJSON_AddStringToObject(a, "text", text);
    } else cJSON_AddNullToObject(o, "alert");
    return print(o);
}

/* ---- ngày tháng, thời tiết ---- */

static void add_date(cJSON *o, int day)
{
    char s[40];
    date_t d = day_solar(day);
    snprintf(s, sizeof(s), "%04d-%02d-%02d", d.y, d.m, d.d);
    cJSON_AddStringToObject(o, "date", s);
    cJSON_AddStringToObject(o, "weekday", WEEKDAY[day % 7]);
}

/* Các đợt mưa trong khoảng giờ [from, to); tạnh dưới 3 giờ thì vẫn là một đợt */
static void add_rain(cJSON *o, const wx_t *w, int from, int to)
{
    cJSON *list = cJSON_AddArrayToObject(o, "rain");
    for (int i = from; i < to; i++) {
        if (w->hour[i].kind < WX_DRIZZLE) continue;
        int last = i;
        for (int k = i + 1; k < to && k <= last + 3; k++) if (w->hour[k].kind >= WX_DRIZZLE) last = k;
        char s[16];
        snprintf(s, sizeof(s), "%02d:00-%02d:00", i % 24, last % 24 + 1);
        cJSON_AddItemToArray(list, cJSON_CreateString(s));
        i = last;
    }
}

static char *get_weather(const cJSON *args)
{
    char place[64], text[64], label[32];
    int day = 0, hour, age;
    if (int_arg(args, "day", 0, WX_DAYS - 1, &day) == ARG_BAD) return FAIL("day phải là số nguyên từ 0 đến %d.", WX_DAYS - 1);
    if (!panel_place(place, sizeof(place))) {
        panel_open("weather");                /* chưa chọn nơi thì mở màn chọn nơi */
        return FAIL("Panel chưa chọn nơi xem thời tiết. Đã mở màn chọn nơi.");
    }
    const wx_t *w = panel_weather(&hour, &age);
    if (!w) return FAIL("Chưa lấy được dự báo.");
    int d = hour / 24 + day, from = day ? d * 24 : hour, to = d * 24 + 24;
    if (d >= w->days || to > w->hours) return FAIL("Chưa có dự báo cho ngày đó.");
    int number = day_number(1970, 1, 1) + (int)((w->start + w->offset) / 86400) + d;
    if (day) snprintf(text, sizeof(text), "%s, %d đến %d độ", weather_name(w->day[d].kind, false), w->day[d].low, w->day[d].high);
    else weather_summary(w, from, false, text, sizeof(text));
    date_t t = day_solar(number);
    if (day < 2) snprintf(label, sizeof(label), day ? "Ngày mai" : "Hôm nay");
    else snprintf(label, sizeof(label), "%s, %d/%d", WEEKDAY[number % 7], t.d, t.m);

    cJSON *o = cJSON_CreateObject();
    cJSON_AddStringToObject(o, "place", place);
    add_date(o, number);
    if (!day) cJSON_AddNumberToObject(o, "now", w->hour[hour].temp);
    cJSON_AddNumberToObject(o, "high", w->day[d].high);
    cJSON_AddNumberToObject(o, "low", w->day[d].low);
    cJSON_AddStringToObject(o, "summary", text);
    add_rain(o, w, from, to);
    cJSON *list = cJSON_AddArrayToObject(o, "hours");
    for (int i = (from + 2) / 3 * 3; i < to; i += 3) {
        char at[8];
        cJSON *h = cJSON_CreateObject();
        snprintf(at, sizeof(at), "%02d:00", i % 24);
        cJSON_AddStringToObject(h, "at", at);
        cJSON_AddNumberToObject(h, "temp", w->hour[i].temp);
        cJSON_AddNumberToObject(h, "rain_chance", w->hour[i].chance);
        cJSON_AddItemToArray(list, h);
    }
    cJSON_AddNumberToObject(o, "age_minutes", age / 60);
    panel_show_forecast(label, text, day ? w->day[d].high : w->hour[hour].temp, day ? w->day[d].kind : w->hour[hour].kind);
    return print(o);
}

static char *look_up_day(const cJSON *args)
{
    const char *solar = str_arg(args, "date"), *lunar = str_arg(args, "lunar");
    int now = today(), day = now, m, d, used = 0;
    char s[48];
    if (solar && lunar) return FAIL("Chỉ dùng một trong hai: date hoặc lunar.");
    if (solar) {
        char *err = parse_day(solar, &day);
        if (err) return err;
    } else if (!now) return FAIL("Panel chưa có giờ đúng, cần date.");
    if (lunar) {
        if (sscanf(lunar, "%2d/%2d%n", &d, &m, &used) != 2 || lunar[used] || m < 1 || m > 12 || d < 1 || d > 30) return FAIL("lunar phải có dạng ngày/tháng âm lịch, ví dụ 15/7.");
        int end = now + 3 * 384;              /* có tháng chỉ 29 ngày, nên ngày 30 có thể vắng vài năm */
        for (;; day++) {
            date_t l = day_lunar(day);
            if (l.d == d && l.m == m && !l.leap) break;
            if (day == end) return FAIL("Mấy năm tới không có ngày %s âm lịch.", lunar);
        }
    }
    date_t l = day_lunar(day);
    cJSON *o = cJSON_CreateObject();
    add_date(o, day);
    cJSON *a = cJSON_AddObjectToObject(o, "lunar");
    cJSON_AddNumberToObject(a, "day", l.d);
    cJSON_AddNumberToObject(a, "month", l.m);
    cJSON_AddBoolToObject(a, "leap_month", l.leap);
    lunar_year_name(l.y, s, sizeof(s));
    cJSON_AddStringToObject(a, "year", s);
    lunar_day_name(day, s, sizeof(s));
    cJSON_AddStringToObject(a, "day_name", s);
    if (day_event(day, s, sizeof(s))) cJSON_AddStringToObject(o, "event", s);
    if (now) cJSON_AddNumberToObject(o, "days_from_today", day - now);
    return print(o);
}

/* ---- bảng tool ---- */

#define OBJECT(props) "{\"type\":\"object\",\"properties\":{" props "},\"additionalProperties\":false}"
#define NEEDS(name, props) "{\"type\":\"object\",\"properties\":{" props "},\"required\":[\"" name "\"],\"additionalProperties\":false}"
#define INT(name, min, max) "\"" name "\":{\"type\":\"integer\",\"minimum\":" #min ",\"maximum\":" #max "}"
#define STR(name, text) "\"" name "\":{\"type\":\"string\",\"description\":\"" text "\"}"
#define BOOL(name) "\"" name "\":{\"type\":\"boolean\"}"
#define ANY_INT(name) "\"" name "\":{\"type\":\"integer\"}"
#define REMINDER_WHEN INT("in_minutes", 1, 527040) "," STR("time", "24-hour HH:MM.") "," \
    STR("date", "today, tomorrow, mon..sun, or YYYY-MM-DD. Not with repeat.") "," STR("repeat", "none, daily, weekdays, or days such as mon,thu.") "," \
    "\"wake_up\":{\"type\":\"boolean\",\"description\":\"true for an alarm clock that wakes the user.\"}"

static const struct { const char *name, *description, *schema; char *(*run)(const cJSON *args); } TOOL[] = {
    { "self.get_device_status",
      "Current state of this panel: volume, brightness, wake word, do not disturb, Wi-Fi signal, open screen, music, running timers with their ids and seconds left, "
      "and any ringing alert. Use it to answer questions about the panel, including how long a timer has left.",
      OBJECT(""), get_status },
    { "self.audio_speaker.set_volume",
      "Set the speaker volume. Pass `volume` for an exact level, or `delta` for \"louder\"/\"quieter\" (use 15 when the user gives no amount). "
      "Pass exactly one. No need to read the status first.",
      OBJECT(INT("volume", 0, 100) "," INT("delta", -100, 100)), set_volume },
    { "self.screen.set_brightness",
      "Set the screen brightness. Pass `brightness` for an exact level, or `delta` for \"brighter\"/\"dimmer\" (use 20 when the user gives no amount). "
      "Pass exactly one.",
      OBJECT(INT("brightness", 5, 100) "," INT("delta", -100, 100)), set_brightness },
    { "self.screen.open", "Show a screen on the panel. Only when the user asks to see or open it.",
      NEEDS("screen", "\"screen\":{\"type\":\"string\"}"), open_screen },
    { "self.screen.sleep", "Dim the panel to its clock screen once this conversation ends. Also call `handle_exit_intent` in the same turn.",
      OBJECT(""), sleep_screen },
    { "self.timer.start",
      "Start a countdown on the panel, up to 3 hours, at most 3 at once. For \"in 10 minutes\" or \"time my eggs\". Not for a clock time or a date: use `self.reminder.create`.",
      NEEDS("seconds", INT("seconds", 1, 10800) "," STR("name", "What the timer is for, in the user's words. Omit if they did not say.")), start_timer },
    { "self.timer.update",
      "Add or remove time (`add_seconds`, may be negative), pause or resume a running timer. Omit `id` when only one timer exists.",
      OBJECT(INT("id", 1, 3) "," INT("add_seconds", -10800, 10800) "," BOOL("paused")), update_timer },
    { "self.timer.cancel",
      "Cancel a running timer, or all of them. Omit `id` when only one timer exists. To stop one that is already ringing, use `self.alert.dismiss`.",
      OBJECT(INT("id", 1, 3) "," BOOL("all")), cancel_timer },
    { "self.reminder.create",
      "Set a reminder kept on the panel, which rings by itself even when offline. Pass `in_minutes`, or `time` with optional `date` or `repeat`. "
      "Without `date` it is the next time that clock time comes. The panel works out dates, so pass \"tomorrow\" or \"fri\" as said. "
      "For an alarm clock (\"wake me at 6:30\"), set `wake_up`: music fades in, and once the user taps, the panel reads a morning briefing with "
      "the date, weather and today's reminders. Then `text` can be a short greeting. Say the resulting day and time back to the user.",
      NEEDS("text", STR("text", "What to remind, in the user's words, without the time.") "," REMINDER_WHEN), create_reminder },
    { "self.reminder.list", "All reminders on the panel, with ids and times, and the panel's current time.", OBJECT(""), list_reminders },
    { "self.reminder.update",
      "Change a reminder's text or time. `time` moves every repeat; `in_minutes` moves only the next one. Omit `id` when only one exists.",
      OBJECT(ANY_INT("id") "," STR("text", "New text.") "," REMINDER_WHEN), update_reminder },
    { "self.reminder.cancel",
      "Delete a reminder, or all of them. For a repeating one, `next_only` skips just the next time. If the user is vague about which, ask. Omit `id` when only one exists.",
      OBJECT(ANY_INT("id") "," BOOL("next_only") "," BOOL("all")), cancel_reminder },
    { "self.todo.add",
      "Add one thing to the user's to-do list shown on this panel, such as shopping or chores. One call per thing. "
      "The list has no times and never rings: if the user gives a time, use `self.reminder.create`. Not for work you do yourself.",
      NEEDS("text", STR("text", "What to do, in the user's words.")), add_todo },
    { "self.todo.list", "The user's to-do list on this panel, with ids: what is left, and what was done today.", OBJECT(""), list_todos },
    { "self.todo.complete",
      "Mark a to-do as done, or `all` of them. `done` false puts a finished one back on the list. Omit `id` when only one matches; otherwise get it from `self.todo.list`.",
      OBJECT(ANY_INT("id") "," BOOL("done") "," BOOL("all")), complete_todo },
    { "self.todo.remove",
      "Delete an unfinished to-do the user no longer wants, or `all` of them. If they did it, use `self.todo.complete` instead. Omit `id` when only one is left.",
      OBJECT(ANY_INT("id") "," BOOL("all")), remove_todo },
    { "self.alert.dismiss",
      "Stop the timer or reminder alert that is showing now. For \"remind me again in 10 minutes\", pass `snooze_minutes`.",
      OBJECT(INT("snooze_minutes", 1, 180)), dismiss_alert },
    { "self.wake_word.set_enabled",
      "Turn listening for the wake word on or off. When it is off, the user has to tap the microphone to talk.",
      NEEDS("enabled", BOOL("enabled")), set_wake_word },
    { "self.do_not_disturb.set",
      "Turn do not disturb on or off. While it is on, reminders show silently; alarms and timers still ring. "
      "Pass `minutes` only if the user says how long; otherwise it lasts until the end time set on the panel, normally 06:00.",
      NEEDS("enabled", BOOL("enabled") "," INT("minutes", 1, 1440)), set_quiet },
    { "self.music.search",
      "Search YouTube Music and show up to 5 songs on this panel, without playing. Use it when the user wants to see or choose songs. "
      "Then call self.music.play with the `number` they pick.",
      NEEDS("query", STR("query", "Title, artist, or a mood.")), search_music },
    { "self.music.play",
      "Play a song on this panel, followed by similar songs. Pass `query` with what the user asked for (title, artist, or a mood) to play the best match, "
      "or `number` to play a result of self.music.search. "
      "Music only starts once this conversation ends, so answer in a few words and also call `handle_exit_intent` in the same turn.",
      OBJECT(STR("query", "For example \\\"Lạc Trôi Sơn Tùng\\\".") "," INT("number", 1, 5)), play_music },
    { "self.music.control", "Pause, resume, skip or stop the music on this panel. `action`: pause, resume, next, previous, stop. Music is silent while you talk.",
      NEEDS("action", "\"action\":{\"type\":\"string\",\"enum\":[\"pause\",\"resume\",\"next\",\"previous\",\"stop\"]}"), control_music },
    { "self.weather.get", "Forecast for the place set on this panel: `day` 0 is today, up to 7 days ahead. It cannot look up other places.",
      OBJECT(INT("day", 0, 7)), get_weather },
    { "self.calendar.lookup",
      "Convert between the solar and Vietnamese lunar calendars, with weekday, holiday and days from today. Never work out lunar dates yourself. "
      "Pass `date` for a solar date, `lunar` for the next time a lunar date occurs (Tet is 1/1), or nothing for today.",
      OBJECT(STR("date", "Solar date, YYYY-MM-DD.") "," STR("lunar", "Lunar day/month, for example 15/7.")), look_up_day },
};
#define TOOLS (sizeof(TOOL) / sizeof(*TOOL))

char *device_tools_list(void)
{
    cJSON *list = cJSON_CreateArray();
    for (size_t i = 0; i < TOOLS; i++) {
        cJSON *t = cJSON_CreateObject();
        cJSON_AddStringToObject(t, "name", TOOL[i].name);
        cJSON_AddStringToObject(t, "description", TOOL[i].description);
        cJSON *schema = cJSON_Parse(TOOL[i].schema);
        if (TOOL[i].run == open_screen) add_screens(cJSON_GetObjectItem(cJSON_GetObjectItem(schema, "properties"), "screen"));
        cJSON_AddItemToObject(t, "inputSchema", schema);
        cJSON_AddItemToArray(list, t);
    }
    return print(list);
}

char *device_tools_run(const char *name, const char *args, bool *error)
{
    failed = false;
    cJSON *a = cJSON_Parse(args);
    char *text = NULL;
    for (size_t i = 0; !text && i < TOOLS; i++) if (!strcmp(name, TOOL[i].name)) text = TOOL[i].run(a);
    if (!text && !waiting) text = FAIL("Panel không có tool này.");
    cJSON_Delete(a);
    *error = failed;
    return text;
}

char *device_tools_poll(bool *error)
{
    struct timespec now;
    clock_gettime(CLOCK_MONOTONIC, &now);
    failed = false;
    char *text = waiting(now.tv_sec - wait_from.tv_sec >= MUSIC_WAIT_S);
    if (text) waiting = NULL;
    *error = failed;
    return text;
}
