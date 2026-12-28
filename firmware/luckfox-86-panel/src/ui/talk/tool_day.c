/* Tool thời tiết và lịch */
#include "tool.h"
#include "device_tools.h"
#include "lunar.h"
#include <stdio.h>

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
    if (int_arg(args, "day", 0, WX_DAYS - 1, &day) == ARG_BAD) return tool_fail("day phải là số nguyên từ 0 đến %d.", WX_DAYS - 1);
    if (!panel_place(place, sizeof(place))) {
        panel_open("weather");                /* chưa chọn nơi thì mở màn chọn nơi */
        return tool_fail("Panel chưa chọn nơi xem thời tiết. Đã mở màn chọn nơi.");
    }
    const wx_t *w = panel_weather(&hour, &age);
    if (!w) return tool_fail("Chưa lấy được dự báo.");
    int d = hour / 24 + day, from = day ? d * 24 : hour, to = d * 24 + 24;
    if (d >= w->days || to > w->hours) return tool_fail("Chưa có dự báo cho ngày đó.");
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
    return tool_print(o);
}

static char *look_up_day(const cJSON *args)
{
    const char *solar = str_arg(args, "date"), *lunar = str_arg(args, "lunar");
    int now = day_today(), day = now, m, d, used = 0;
    char s[48];
    if (solar && lunar) return tool_fail("Chỉ dùng một trong hai: date hoặc lunar.");
    if (solar) {
        char *err = parse_day(solar, &day);
        if (err) return err;
    } else if (!now) return tool_fail("Panel chưa có giờ đúng, cần date.");
    if (lunar) {
        if (sscanf(lunar, "%2d/%2d%n", &d, &m, &used) != 2 || lunar[used] || m < 1 || m > 12 || d < 1 || d > 30) return tool_fail("lunar phải có dạng ngày/tháng âm lịch, ví dụ 15/7.");
        int end = now + 3 * 384;              /* có tháng chỉ 29 ngày, nên ngày 30 có thể vắng vài năm */
        for (;; day++) {
            date_t l = day_lunar(day);
            if (l.d == d && l.m == m && !l.leap) break;
            if (day == end) return tool_fail("Mấy năm tới không có ngày %s âm lịch.", lunar);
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
    return tool_print(o);
}

const tool_t TOOL_DAY[] = {
    { "self.weather.get", "Forecast for the place set on this panel: `day` 0 is today, up to 7 days ahead. It cannot look up other places.",
      OBJECT(INT("day", 0, 7)), get_weather },
    { "self.calendar.lookup",
      "Convert between the solar and Vietnamese lunar calendars, with weekday, holiday and days from today. Never work out lunar dates yourself. "
      "Pass `date` for a solar date, `lunar` for the next time a lunar date occurs (Tet is 1/1), or nothing for today.",
      OBJECT(STR("date", "Solar date, YYYY-MM-DD.") "," STR("lunar", "Lunar day/month, for example 15/7.")), look_up_day },
    { 0 }
};
