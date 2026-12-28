#include "reminder.h"
#include "cJSON.h"
#include "lang.h"
#include "log.h"
#include "lunar.h"
#include "storage.h"
#include "utf8.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define FILE_MAX 8192                         /* đủ REMINDERS cái, kể cả khi mọi ký tự đều phải thêm dấu \\ */

static reminder_t item[REMINDERS];
const reminder_t *const reminder = item;
int reminder_count, reminder_rev;
bool reminder_saved = true;

static int last_id;
static bool persist;

/* ---- lưu: một dòng JSON ---- */

static void changed(void)
{
    reminder_rev++;
    if (!persist) return;
    cJSON *list = cJSON_CreateArray();
    for (int i = 0; i < reminder_count; i++) {
        const reminder_t *r = &item[i];
        cJSON *o = cJSON_CreateObject();
        cJSON_AddNumberToObject(o, "id", r->id);
        cJSON_AddNumberToObject(o, "at", (double)r->at);
        cJSON_AddNumberToObject(o, "days", r->days);
        cJSON_AddNumberToObject(o, "clock", r->clock);
        cJSON_AddStringToObject(o, "text", r->text);
        if (r->wake) cJSON_AddTrueToObject(o, "wake");
        cJSON_AddItemToArray(list, o);
    }
    char *s = cJSON_PrintUnformatted(list);
    reminder_saved = s && store_set_str("reminders", s);
    free(s);
    cJSON_Delete(list);
}

static int insert(reminder_t r)
{
    int i = reminder_count++;
    for (; i > 0 && item[i - 1].at > r.at; i--) item[i] = item[i - 1];
    item[i] = r;
    return i;
}

static void take(int i) { memmove(&item[i], &item[i + 1], sizeof(item[0]) * (size_t)(--reminder_count - i)); }

static int number(const cJSON *o, const char *key)
{
    const cJSON *v = cJSON_GetObjectItemCaseSensitive(o, key);
    return cJSON_IsNumber(v) ? v->valueint : -1;
}

void reminder_load(void)
{
    static char s[FILE_MAX];
    const cJSON *o;
    persist = true;
    store_get_str("reminders", s, sizeof(s));
    if (!s[0]) return;
    cJSON *list = cJSON_Parse(s);
    if (!cJSON_IsArray(list)) log_line("file lời nhắc hỏng, bỏ qua");
    cJSON_ArrayForEach(o, list) {
        const cJSON *at = cJSON_GetObjectItemCaseSensitive(o, "at");
        const char *text = cJSON_GetStringValue(cJSON_GetObjectItemCaseSensitive(o, "text"));
        reminder_t r = { .id = number(o, "id"), .days = number(o, "days"), .clock = number(o, "clock"),
                         .wake = cJSON_IsTrue(cJSON_GetObjectItemCaseSensitive(o, "wake")) };
        if (reminder_count == REMINDERS || !text || !cJSON_IsNumber(at) || r.id < 1 || r.days < 0 || r.days > EVERY_DAY || r.clock < 0 || r.clock >= 1440) continue;
        r.at = (time_t)at->valuedouble;
        utf8_append(r.text, sizeof(r.text), text);
        insert(r);
        if (r.id > last_id) last_id = r.id;
    }
    cJSON_Delete(list);
    reminder_rev++;
}

/* ---- thêm, đổi, bỏ ---- */

int reminder_add(time_t at, int days, bool wake, const char *text)
{
    if (reminder_count == REMINDERS) return -1;
    struct tm tm;
    localtime_r(&at, &tm);
    reminder_t r = { .id = ++last_id, .at = at, .days = days, .clock = tm.tm_hour * 60 + tm.tm_min, .wake = wake };
    utf8_append(r.text, sizeof(r.text), text);
    int i = insert(r);
    changed();
    if (reminder_saved) return i;
    reminder_remove(i);
    return -2;
}

bool reminder_cancel(int i)
{
    reminder_t old = item[i];
    reminder_remove(i);
    if (reminder_saved) return true;
    insert(old);
    changed();
    return false;
}

void reminder_remove(int i)
{
    take(i);
    changed();
}

int reminder_put(int i, reminder_t r)
{
    take(i);
    i = insert(r);
    changed();
    return i;
}

void reminder_hide(int i, uint32_t gone) { item[i].gone = gone; }

int reminder_find(int id)
{
    for (int i = 0; i < reminder_count; i++) if (item[i].id == id) return i;
    return -1;
}

int reminder_postpone(int i, int seconds)
{
    reminder_t r = item[i];
    r.at += seconds;
    return reminder_put(i, r);
}

const reminder_t *reminder_next(void)
{
    for (int i = 0; i < reminder_count; i++) if (!item[i].gone && !item[i].ringing) return &item[i];
    return NULL;
}

/* ---- giờ nhắc ---- */

int reminder_parse_clock(const char *s)
{
    int h, m, used = 0;
    return sscanf(s, "%2d:%2d%n", &h, &m, &used) != 2 || s[used] || h < 0 || h > 23 || m < 0 || m > 59 ? -1 : h * 60 + m;
}

static time_t time_on(int day, int clock)
{
    date_t d = day_solar(day);
    struct tm tm = { .tm_year = d.y - 1900, .tm_mon = d.m - 1, .tm_mday = d.d, .tm_hour = clock / 60, .tm_min = clock % 60, .tm_isdst = -1 };
    return mktime(&tm);
}

time_t reminder_at(int day, int clock, time_t now)
{
    if (!day) {
        time_t at = time_on(day_of(now), clock);
        return at > now ? at : time_on(day_of(now) + 1, clock);
    }
    if (day_solar(day).y > 2037) return -1;
    time_t at = time_on(day, clock);
    return at > now ? at : 0;
}

/* ---- lặp lại, reo ---- */

time_t reminder_after(const reminder_t *r, time_t t)
{
    struct tm from;
    localtime_r(&t, &from);
    for (int k = 0;; k++) {                   /* chậm nhất là đúng thứ này tuần sau */
        struct tm tm = { .tm_year = from.tm_year, .tm_mon = from.tm_mon, .tm_mday = from.tm_mday + k,
                         .tm_hour = r->clock / 60, .tm_min = r->clock % 60, .tm_isdst = -1 };
        time_t at = mktime(&tm);
        if (at > t && r->days >> (tm.tm_wday + 6) % 7 & 1) return at;
    }
}

int reminder_skip(int i)
{
    reminder_t r = item[i];
    time_t now = time(NULL);
    r.at = reminder_after(&r, r.at > now ? r.at : now);      /* đã lùi quá giờ lặp thì không quay lại giờ đó */
    r.ringing = false;
    return reminder_put(i, r);
}

bool reminder_due(int i, time_t now)
{
    reminder_t *r = &item[i];
    if (r->gone || r->at > now) return false;
    bool again = !r->ringing;
    for (time_t at; r->days && (at = reminder_after(r, r->at)) <= now; again = true) r->at = at;
    r->ringing = true;
    return again;
}

void reminder_done(int id)
{
    int i = reminder_find(id);
    if (i < 0 || !item[i].ringing) return;               /* vừa được bỏ hoặc đổi giờ bằng giọng nói */
    if (item[i].days) reminder_skip(i);
    else reminder_remove(i);
}

void reminder_snooze(int id, int seconds)
{
    int i = reminder_find(id);
    if (i < 0) return;
    reminder_t r = item[i];
    r.at = time(NULL) + seconds;
    r.ringing = false;
    reminder_put(i, r);
}

bool reminder_night(int hour) { return hour >= 22 || hour < 6; }

/* ---- chữ ---- */

static const char *const DAY_NAME[7] = { "CN", "T2", "T3", "T4", "T5", "T6", "T7" };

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
    int n = days_until(at, now);
    struct tm tm;
    localtime_r(&at, &tm);
    if (n == 0) out[0] = 0;
    else if (n == 1) snprintf(out, cap, tr("Mai"));
    else if (n > 1 && n < 7) snprintf(out, cap, "%s %d/%d", tr(DAY_NAME[tm.tm_wday]), tm.tm_mday, tm.tm_mon + 1);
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
    if (min < 1) snprintf(out, cap, tr("sắp đến giờ"));
    else if (min < 60) snprintf(out, cap, tr("còn %ld phút"), min);
    else if (min >= 600) out[0] = 0;
    else if (min % 60) snprintf(out, cap, tr("còn %ld giờ %ld phút"), min / 60, min % 60);
    else snprintf(out, cap, tr("còn %ld giờ"), min / 60);
}

void reminder_repeat(int days, char *out, size_t cap)
{
    int n = 0, off = 0;
    out[0] = 0;
    for (int d = 0; d < 7; d++) {
        if (days >> d & 1) n++;
        else off = d;
    }
    if (n == 7) snprintf(out, cap, tr("hằng ngày"));
    else if (days == 31) snprintf(out, cap, tr("T2 đến T6"));
    else if (n == 6) snprintf(out, cap, tr("trừ %s"), tr(DAY_NAME[(off + 1) % 7]));
    else for (int d = 0; d < 7; d++) if (days >> d & 1) snprintf(out + strlen(out), cap - strlen(out), "%s%s", out[0] ? " " : "", tr(DAY_NAME[(d + 1) % 7]));
}
