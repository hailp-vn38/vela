#include "device_tools.h"
#include "alert.h"
#include "answer.h"
#include "backlight.h"
#include "cJSON.h"
#include "countdown.h"
#include "lunar.h"
#include "protocol.h"
#include "reminder.h"
#include "speaker.h"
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
    { "calendar", "màn lịch" }, { "reminder", "màn lời nhắc" }, { "settings", "màn cài đặt" } };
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
        if (!strcmp(id, "reminder") && !reminder_next()) return FAIL("Panel chưa có lời nhắc nào.");      /* như màn ứng dụng: chưa có thì không mời mở */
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
    utf8_append(name, sizeof(name), given && given[0] ? given : "Hẹn giờ");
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
        for (int i = 0; i < COUNTDOWNS; i++) countdown[i].on = false;
        return say("Đã hủy %d hẹn giờ.", n);
    }
    int i = pick_timer(args, &err);
    if (i < 0) return err;
    countdown[i].on = false;
    return say("Đã hủy hẹn giờ %d \"%s\".", i + 1, countdown[i].text);
}

static char *dismiss_alert(const cJSON *args)
{
    (void)args;
    const char *at, *text;
    char name[256] = "";
    bool count;
    if (!alert_active()) return FAIL("Không có chuông nào đang hiện.");
    alert_get(&at, &text, &count);
    utf8_append(name, sizeof(name), text);
    alert_close();
    return say("Đã tắt chuông \"%s\".%s", name, alert_active() ? " Còn chuông khác chưa xem." : "");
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
    cJSON *wifi = cJSON_AddObjectToObject(o, "wifi");         /* không trả tên mạng: kết quả tool được gửi tới nhà cung cấp LLM */
    bool on = wifi_link(NULL, 0, &dbm);
    cJSON_AddBoolToObject(wifi, "connected", on);
    if (on) cJSON_AddStringToObject(wifi, "signal", dbm >= -60 ? "strong" : dbm >= -70 ? "medium" : "weak");
    cJSON_AddStringToObject(o, "screen", panel_screen());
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

static const char *const WEEKDAY[] = { "Thứ hai", "Thứ ba", "Thứ tư", "Thứ năm", "Thứ sáu", "Thứ bảy", "Chủ nhật" };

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

static int today(void)
{
    time_t t = time(NULL);
    struct tm tm;
    localtime_r(&t, &tm);
    return tm.tm_year + 1900 < 2024 ? 0 : day_number(tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday);     /* 0: chưa có giờ thật */
}

static char *look_up_day(const cJSON *args)
{
    const char *solar = str_arg(args, "date"), *lunar = str_arg(args, "lunar");
    int now = today(), day = now, y, m, d, used = 0;
    char s[48];
    if (solar && lunar) return FAIL("Chỉ dùng một trong hai: date hoặc lunar.");
    if (solar) {
        if (sscanf(solar, "%4d-%2d-%2d%n", &y, &m, &d, &used) != 3 || solar[used] || y < 1901 || y > 2099 || m < 1 || m > 12 || d < 1) return FAIL("date phải có dạng YYYY-MM-DD, từ năm 1901 đến 2099.");
        day = day_number(y, m, d);
        if (day_solar(day).d != d) return FAIL("Không có ngày %d/%d/%d.", d, m, y);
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

static const struct { const char *name, *description, *schema; char *(*run)(const cJSON *args); } TOOL[] = {
    { "self.get_device_status",
      "Current state of this panel: volume, brightness, wake word, Wi-Fi signal, open screen, running timers with their ids and seconds left, "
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
      "Start a countdown on the panel, up to 3 hours, at most 3 at once. For \"in 10 minutes\" or \"time my eggs\". Not for a clock time or a date.",
      NEEDS("seconds", INT("seconds", 1, 10800) "," STR("name", "What the timer is for, in the user's words. Omit if they did not say.")), start_timer },
    { "self.timer.update",
      "Add or remove time (`add_seconds`, may be negative), pause or resume a running timer. Omit `id` when only one timer exists.",
      OBJECT(INT("id", 1, 3) "," INT("add_seconds", -10800, 10800) "," BOOL("paused")), update_timer },
    { "self.timer.cancel",
      "Cancel a running timer, or all of them. Omit `id` when only one timer exists. To stop one that is already ringing, use `self.alert.dismiss`.",
      OBJECT(INT("id", 1, 3) "," BOOL("all")), cancel_timer },
    { "self.alert.dismiss", "Stop the timer or reminder alert that is showing now.", OBJECT(""), dismiss_alert },
    { "self.wake_word.set_enabled",
      "Turn listening for the wake word on or off. When it is off, the user has to tap the microphone to talk.",
      NEEDS("enabled", BOOL("enabled")), set_wake_word },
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
    if (!text) text = FAIL("Panel không có tool này.");
    cJSON_Delete(a);
    *error = failed;
    return text;
}
