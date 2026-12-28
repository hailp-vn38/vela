#include "web_action.h"
#include "cJSON.h"
#include "countdown.h"
#include "lang.h"
#include "reminder.h"
#include "scenery.h"
#include "slogan.h"
#include "todo.h"
#include <stdio.h>
#include <string.h>
#include <time.h>

#define BAD "bad_request"

static const cJSON *get(const cJSON *o, const char *key) { return cJSON_GetObjectItemCaseSensitive(o, key); }

static bool whole(const cJSON *v, int min, int max, int *out)
{
    if (!cJSON_IsNumber(v) || v->valuedouble != v->valueint || v->valueint < min || v->valueint > max) return false;
    *out = v->valueint;
    return true;
}

/* Bỏ ký tự điều khiển. Rỗng hoặc toàn dấu cách thì out rỗng */
static const char *copy_text(const cJSON *v, char *out, size_t cap)
{
    const char *s = cJSON_GetStringValue(v);
    out[0] = 0;
    if (!s) return v ? BAD : NULL;
    if (strlen(s) >= cap) return "too_long";
    if (!s[strspn(s, " \t\r\n")]) return NULL;
    strcpy(out, s);
    for (char *c = out; *c; c++) if ((unsigned char)*c < ' ') *c = ' ';
    return NULL;
}

/* ---- hẹn giờ ---- */

static const char *timer_start(const cJSON *o)
{
    char name[sizeof(countdown[0].text)];
    int seconds;
    if (!whole(get(o, "seconds"), 1, COUNTDOWN_MAX, &seconds)) return BAD;
    const char *err = copy_text(get(o, "name"), name, sizeof(name));
    if (err) return err;
    return countdown_start(seconds, name[0] ? name : tr("Hẹn giờ")) < 0 ? "full" : NULL;
}

static const char *timer_change(const cJSON *o, bool cancel)
{
    const cJSON *paused = get(o, "paused");
    int id, i = 0;
    if (!whole(get(o, "id"), 1, 1000000000, &id) || (!cancel && !cJSON_IsBool(paused))) return BAD;
    while (i < COUNTDOWNS && (!countdown[i].on || countdown[i].id != id)) i++;
    if (i == COUNTDOWNS) return "gone";
    if (cancel) countdown_cancel(i);
    else if (cJSON_IsTrue(paused) != (countdown[i].held != 0)) countdown_hold(i);
    return NULL;
}

/* ---- lời nhắc ---- */

/* Giờ nhắc theo giờ của panel, không theo giờ của trình duyệt. Tới năm 2037: time_t trên bo có 32 bit */
static const char *next_time(const cJSON *o, reminder_t *r)
{
    const char *clock = cJSON_GetStringValue(get(o, "time")), *date = cJSON_GetStringValue(get(o, "date"));
    const cJSON *days = get(o, "days");
    int h, m, y, mon, d, used = 0;
    time_t now = time(NULL);
    struct tm tm;
    localtime_r(&now, &tm);
    if (!clock || sscanf(clock, "%2d:%2d%n", &h, &m, &used) != 2 || clock[used] || h < 0 || h > 23 || m < 0 || m > 59) return BAD;
    if ((days && !whole(days, 0, EVERY_DAY, &r->days)) || (r->days && date)) return BAD;
    if (tm.tm_year < 124) return "no_clock";
    r->clock = h * 60 + m;
    if (r->days) { r->at = reminder_after(r, now); return NULL; }
    tm.tm_hour = h;
    tm.tm_min = m;
    tm.tm_sec = 0;
    tm.tm_isdst = -1;
    if (date) {
        used = 0;
        if (sscanf(date, "%4d-%2d-%2d%n", &y, &mon, &d, &used) != 3 || date[used] || y < 1970 || y > 2037 || mon < 1 || mon > 12 || d < 1) return BAD;
        tm.tm_year = y - 1900;
        tm.tm_mon = mon - 1;
        tm.tm_mday = d;
    }
    struct tm want = tm;
    r->at = mktime(&tm);
    if (date && tm.tm_mday != d) return BAD;             /* 31/2 */
    if (r->at > now) return NULL;
    if (date) return "past";
    want.tm_mday++;
    r->at = mktime(&want);
    return NULL;
}

static const char *add_reminder(const cJSON *o)
{
    reminder_t r = { 0 };
    const cJSON *wake = get(o, "wake");
    const char *err = copy_text(get(o, "text"), r.text, sizeof(r.text));
    if (!err && (!r.text[0] || (wake && !cJSON_IsBool(wake)))) err = BAD;
    if (!err) err = next_time(o, &r);
    if (err) return err;
    int i = reminder_add(r.at, r.days, cJSON_IsTrue(wake), r.text);
    if (i < 0) return "full";
    if (reminder_saved) return NULL;
    reminder_remove(i);
    return "unsaved";
}

static const char *remove_reminder(const cJSON *o)
{
    int id;
    if (!whole(get(o, "id"), 1, 1000000000, &id)) return BAD;
    int i = reminder_find(id);
    if (i < 0 || reminder[i].gone) return "gone";
    reminder_t old = reminder[i];
    reminder_remove(i);
    if (reminder_saved) return NULL;
    reminder_put(reminder_add(old.at, old.days, old.wake, old.text), old);       /* chưa ghi được: để lại, kẻo khởi động lại thì nó hiện về */
    return "unsaved";
}

/* ---- việc cần làm ---- */

static const char *add_todo(const cJSON *o)
{
    char text[TODO_TEXT];
    const char *err = copy_text(get(o, "text"), text, sizeof(text));
    if (err || !text[0]) return err ? err : BAD;
    int i = todo_add(text);
    if (i < 0) return "full";
    if (todo_saved) return NULL;
    todo_remove(i);
    return "unsaved";
}

static const char *change_todo(const cJSON *o, bool remove)
{
    const cJSON *done = get(o, "done");
    int id;
    if (!whole(get(o, "id"), 1, 1000000000, &id) || (!remove && !cJSON_IsBool(done))) return BAD;
    int i = todo_find(id);
    if (i < 0) return "gone";
    if (remove) todo_remove(i);
    else if (cJSON_IsTrue(done)) { if (i < todo_open) todo_finish(i); }
    else if (i >= todo_open) todo_redo(i);
    else if (todo[i].ticked) { todo_tick(i, 0); todo_rev++; }      /* vừa chạm xong trên panel, chưa hết hạn hoàn tác; rev để màn vẽ lại */
    return todo_saved ? NULL : "memory_only";
}

const char *web_action(const cJSON *o)
{
    const char *name = cJSON_GetStringValue(get(o, "action"));
    if (!name) return BAD;
    if (!strcmp(name, "timer_start")) return timer_start(o);
    if (!strcmp(name, "timer_pause")) return timer_change(o, false);
    if (!strcmp(name, "timer_cancel")) return timer_change(o, true);
    if (!strcmp(name, "reminder_add")) return add_reminder(o);
    if (!strcmp(name, "reminder_remove")) return remove_reminder(o);
    if (!strcmp(name, "todo_add")) return add_todo(o);
    if (!strcmp(name, "todo_done")) return change_todo(o, false);
    if (!strcmp(name, "todo_remove")) return change_todo(o, true);
    if (!strcmp(name, "slogan")) {
        const char *text = cJSON_GetStringValue(get(o, "text"));
        return text ? slogan_set(text) : BAD;
    }
    if (!strcmp(name, "scenery_refresh")) return scenery_refresh() ? NULL : BAD;
    return BAD;
}
