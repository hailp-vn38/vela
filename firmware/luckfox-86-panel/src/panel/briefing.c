#include "briefing.h"
#include "lang.h"
#include "lunar.h"
#include "reminder.h"
#include "utf8.h"
#include <ctype.h>
#include <stdarg.h>
#include <stdio.h>
#include <string.h>

static const char *const WEEKDAY[] = { "Thứ hai", "Thứ ba", "Thứ tư", "Thứ năm", "Thứ sáu", "Thứ bảy", "Chủ nhật" };

static struct tm local(time_t t)
{
    struct tm tm;
    localtime_r(&t, &tm);
    return tm;
}

static int day_of(time_t t)
{
    struct tm tm = local(t);
    return day_number(tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday);
}

bool briefing_hour(time_t now)
{
    int h = local(now).tm_hour;
    return h >= 4 && h < 11;
}

int briefing_work(time_t now, int out[BRIEFING_WORK])
{
    int n = 0;
    for (int i = 0; i < reminder_count; i++) {
        const reminder_t *r = &reminder[i];
        if (r->gone || r->ringing || r->wake || r->at <= now || day_of(r->at) != day_of(now)) continue;
        if (n < BRIEFING_WORK) out[n] = i;
        n++;
    }
    return n;
}

void briefing_day(time_t now, char *date, size_t date_cap, char *lunar, size_t lunar_cap)
{
    char event[64], which[16];
    int day = day_of(now);
    date_t d = day_solar(day), l = day_lunar(day);
    snprintf(date, date_cap, "%s, %d/%d", tr(WEEKDAY[day % 7]), d.d, d.m);
    bool has = day_event(day, event, sizeof(event)) >= DAY_EVENT;       /* rằm, mùng một thường đã nằm trong tên ngày */
    if (l.d == 15) snprintf(which, sizeof(which), tr("Rằm"));
    else snprintf(which, sizeof(which), l.d <= 10 || lang_get() == LANG_EN ? tr("Mùng %d") : "%d", l.d);
    snprintf(lunar, lunar_cap, tr("%s tháng %s%s âm lịch%s%s"), which, lunar_month(l.m), l.leap ? tr(" nhuận") : "", has ? ". " : "", has ? event : "");
}

static void add(char *out, size_t cap, const char *format, ...)
{
    char s[256];
    va_list a;
    va_start(a, format);
    vsnprintf(s, sizeof(s), format, a);
    va_end(a);
    utf8_append(out, cap, s);
}

/* Đổi "18:00" thành "18 giờ", "06:30" thành "6 giờ 30" cho giọng đọc */
static void add_spoken(char *out, size_t cap, const char *s)
{
    char one[2] = "";
    for (int first = 1; *s; first = !isdigit((unsigned char)s[-1])) {
        int h, m, used = 0;
        if (first && isdigit((unsigned char)*s) && sscanf(s, "%2d:%2d%n", &h, &m, &used) == 2 && used == 5 && h < 24 && m < 60 && !isdigit((unsigned char)s[5])) {
            if (m) add(out, cap, "%d giờ %d", h, m);
            else add(out, cap, "%d giờ", h);
            s += used;
            continue;
        }
        size_t have = strlen(out);
        one[0] = *s++;
        if (have + 1 < cap) memcpy(out + have, one, 2);
    }
}

void briefing_text(time_t now, const char *place, const wx_t *w, int hour, char *out, size_t cap)
{
    char s[1024] = "", a[64], b[160];
    int work[BRIEFING_WORK], n = briefing_work(now, work), day = day_of(now), d = hour / 24;
    date_t solar = day_solar(day);
    briefing_day(now, a, sizeof(a), b, sizeof(b));
    if (lang_get() == LANG_EN) add(s, sizeof(s), "Good morning! Today is %s, %d %s. %s. ", tr(WEEKDAY[day % 7]), solar.d, month_en(solar.m), b);
    else add(s, sizeof(s), "Chào buổi sáng! Hôm nay là %s, ngày %d tháng %d, tức %s. ", WEEKDAY[day % 7], solar.d, solar.m, b);
    if (w && d < w->days) {
        weather_summary(w, hour, false, b, sizeof(b));
        add(s, sizeof(s), tr("%s bây giờ %d độ, hôm nay từ %d đến %d độ. "), place, w->hour[hour].temp, w->day[d].low, w->day[d].high);
        add(s, sizeof(s), "%s. ", b);
    }
    if (!n) add(s, sizeof(s), tr("Hôm nay bạn không có lời nhắc nào. "));
    else add(s, sizeof(s), tr_n("Hôm nay bạn có %d lời nhắc. ", n), n);
    for (int i = 0; i < n && i < BRIEFING_WORK; i++) {
        reminder_clock(reminder[work[i]].at, a, sizeof(a));
        add(s, sizeof(s), "%s, %s. ", a, reminder[work[i]].text);
    }
    if (n > BRIEFING_WORK) add(s, sizeof(s), tr("Và %d việc khác. "), n - BRIEFING_WORK);
    add(s, sizeof(s), tr("Chúc bạn một ngày tốt lành!"));
    out[0] = 0;
    if (lang_get() == LANG_EN) utf8_append(out, cap, s);
    else add_spoken(out, cap, s);
}
