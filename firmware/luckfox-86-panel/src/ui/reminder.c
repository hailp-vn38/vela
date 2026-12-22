#include "reminder.h"
#include <stdio.h>
#include <string.h>

reminder_t reminder[REMINDERS];
int reminder_count, reminder_rev;

static int insert(reminder_t r)
{
    int i = reminder_count++;
    for (; i > 0 && reminder[i - 1].at > r.at; i--) reminder[i] = reminder[i - 1];
    reminder[i] = r;
    reminder_rev++;
    return i;
}

int reminder_add(time_t at, const char *text)
{
    if (reminder_count == REMINDERS) return -1;
    reminder_t r = { .at = at };
    size_t n = strlen(text);
    if (n >= sizeof(r.text)) {                /* cắt đúng ranh giới UTF-8 */
        n = sizeof(r.text) - 1;
        while (n && ((unsigned char)text[n] & 0xC0) == 0x80) n--;
    }
    memcpy(r.text, text, n);
    return insert(r);
}

void reminder_remove(int i)
{
    memmove(&reminder[i], &reminder[i + 1], sizeof(reminder[0]) * (size_t)(--reminder_count - i));
    reminder_rev++;
}

int reminder_postpone(int i, int seconds)
{
    reminder_t r = reminder[i];
    r.at += seconds;
    reminder_remove(i);
    return insert(r);
}

const reminder_t *reminder_next(void)
{
    for (int i = 0; i < reminder_count; i++) if (!reminder[i].gone) return &reminder[i];
    return NULL;
}

bool reminder_night(int hour) { return hour >= 22 || hour < 6; }

/* ---- chữ ---- */

void reminder_clock(time_t at, char *out, size_t cap)
{
    struct tm tm;
    localtime_r(&at, &tm);
    snprintf(out, cap, "%02d:%02d", tm.tm_hour, tm.tm_min);
}

static int days_until(time_t at, time_t now)
{
    struct tm a, b;
    localtime_r(&at, &a);
    localtime_r(&now, &b);
    a.tm_hour = b.tm_hour = 12;               /* so giữa trưa với giữa trưa; làm tròn để đổi giờ mùa không lệch ngày */
    a.tm_min = b.tm_min = a.tm_sec = b.tm_sec = 0;
    a.tm_isdst = b.tm_isdst = -1;
    long s = (long)(mktime(&a) - mktime(&b));
    return (int)((s + (s < 0 ? -43200 : 43200)) / 86400);
}

void reminder_day(time_t at, time_t now, char *out, size_t cap)
{
    static const char *const NAME[7] = { "CN", "T2", "T3", "T4", "T5", "T6", "T7" };
    int n = days_until(at, now);
    struct tm tm;
    localtime_r(&at, &tm);
    if (n == 0) out[0] = 0;
    else if (n == 1) snprintf(out, cap, "Mai");
    else if (n > 1 && n < 7) snprintf(out, cap, "%s %d/%d", NAME[tm.tm_wday], tm.tm_mday, tm.tm_mon + 1);
    else snprintf(out, cap, "%d/%d", tm.tm_mday, tm.tm_mon + 1);
}

void reminder_when(time_t at, time_t now, char *out, size_t cap)
{
    char day[16], clock[8];
    int n = days_until(at, now);
    reminder_day(at, now, day, sizeof(day));
    reminder_clock(at, clock, sizeof(clock));
    if (n == 1) snprintf(out, cap, "%s %s", day, clock);
    else snprintf(out, cap, "%s", n ? day : clock);
}

void reminder_left(time_t at, time_t now, char *out, size_t cap)
{
    long min = (long)(at / 60 - now / 60);
    if (min < 1) snprintf(out, cap, "sắp đến giờ");
    else if (min < 60) snprintf(out, cap, "còn %ld phút", min);
    else if (min >= 600) out[0] = 0;
    else if (min % 60) snprintf(out, cap, "còn %ld giờ %ld phút", min / 60, min % 60);
    else snprintf(out, cap, "còn %ld giờ", min / 60);
}
