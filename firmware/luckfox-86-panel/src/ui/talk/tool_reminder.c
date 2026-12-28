/* Tool lời nhắc và báo thức */
#include "tool.h"
#include "lunar.h"
#include "quiet.h"
#include "reminder.h"
#include <stdio.h>
#include <string.h>

static const char *unsaved(void) { return reminder_saved ? "" : TOOL_UNSAVED; }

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

/* Đặt giờ cho r theo in_minutes, time, date, repeat. fresh: r mới, chưa có giờ. Trả câu báo lỗi, hoặc NULL */
static char *when_arg(const cJSON *args, reminder_t *r, bool fresh)
{
    const char *clock = str_arg(args, "time"), *date = str_arg(args, "date"), *repeat = str_arg(args, "repeat");
    int now_day = day_today(), day = 0, minutes = 0;
    time_t now = time(NULL);
    arg_t in = int_arg(args, "in_minutes", 1, 527040, &minutes);
    if (!now_day) return tool_fail("Panel chưa có giờ đúng nên chưa đặt được lời nhắc. Cần nối mạng để lấy giờ.");
    if (in == ARG_BAD) return tool_fail("in_minutes phải là số nguyên từ 1 đến 527040.");
    if (in == ARG_OK) {
        if (clock || date || repeat) return tool_fail("in_minutes không đi cùng time, date hoặc repeat.");
        r->at = now + minutes * 60;
        return NULL;                          /* lời nhắc lặp lại: chỉ dời lần tới */
    }
    if (!clock && !date && !repeat) return fresh ? tool_fail("Cần in_minutes hoặc time.") : NULL;
    if (fresh && !clock) return tool_fail("Cần time, dạng HH:MM. Hỏi người dùng mấy giờ.");
    int minute = r->clock;
    if (clock) {
        if ((minute = reminder_parse_clock(clock)) < 0) return tool_fail("time phải có dạng HH:MM, từ 00:00 đến 23:59.");
    } else if (!r->days) {
        struct tm tm;                         /* chỉ đổi ngày: giữ giờ đang hẹn, cả khi đã lùi */
        localtime_r(&r->at, &tm);
        minute = tm.tm_hour * 60 + tm.tm_min;
    }
    if (repeat && (r->days = parse_repeat(repeat)) < 0) return tool_fail("repeat phải là none, daily, weekdays, hoặc các thứ như mon,thu.");
    r->clock = minute;
    if (r->days) {
        if (date) return tool_fail("Lời nhắc lặp lại không dùng date, chỉ dùng time và repeat.");
        r->at = reminder_after(r, now);
        return NULL;
    }
    int wd = date ? weekday(date) : -1;
    if (!date) day = fresh || day_of(r->at) <= now_day ? 0 : day_of(r->at);
    else if (!strcmp(date, "today")) day = now_day;
    else if (!strcmp(date, "tomorrow")) day = now_day + 1;
    else if (wd >= 0) day = now_day + (wd - now_day % 7 + 7) % 7;
    else {
        char *err = parse_day(date, &day);
        if (err) return err;
    }
    r->at = reminder_at(day, r->clock, now);
    if (!r->at && wd >= 0) r->at = reminder_at(day + 7, r->clock, now);       /* thứ của hôm nay nhưng giờ đã qua: tuần sau */
    if (r->at < 0) return tool_fail("Chỉ đặt được lời nhắc tới hết năm 2037.");
    if (!r->at) return tool_fail("Giờ đó đã qua. Hỏi lại người dùng muốn nhắc lúc nào.");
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
    return tool_say("%s %d \"%s\": %s.%s%s", reminder[i].wake ? "Báo thức" : "Lời nhắc", reminder[i].id, reminder[i].text, when, mute, unsaved());
}

/* Lời nhắc mà lệnh nói tới; -1 thì *err là câu báo lỗi */
static int pick_reminder(const cJSON *args, char **err)
{
    int id = 0, i = -1, n = 0;
    arg_t a = int_arg(args, "id", 1, 1000000000, &id);
    if (a == ARG_BAD) *err = tool_fail("id phải là số nguyên.");
    else if (a == ARG_OK) {
        i = reminder_find(id);
        if (i >= 0 && reminder[i].gone) i = -1;
        if (i < 0) *err = tool_fail("Không có lời nhắc %d. Gọi self.reminder.list để xem id.", id);
    } else {
        for (int k = 0; k < reminder_count; k++) if (!reminder[k].gone) { i = k; n++; }
        if (!n) *err = tool_fail("Panel chưa có lời nhắc nào.");
        else if (n > 1) { *err = tool_fail("Có %d lời nhắc, cần id. Gọi self.reminder.list để xem.", n); i = -1; }
    }
    return i;
}

static char *create_reminder(const cJSON *args)
{
    reminder_t r = { 0 };
    if (!text_arg(args, r.text, sizeof(r.text))) return tool_fail("Cần text: nhắc việc gì.");
    if (bool_arg(args, "wake_up", &r.wake) == ARG_BAD) return tool_fail("wake_up phải là true hoặc false.");
    char *err = when_arg(args, &r, true);
    if (err) return err;
    int i = reminder_add(r.at, r.days, r.wake, r.text);
    if (i == -1) return tool_fail("Đã đủ %d lời nhắc, phải bỏ bớt trước.", REMINDERS);
    if (i < 0) return tool_fail("Panel không lưu được lời nhắc, chưa đặt.");
    return describe_reminder(i);
}

static char *list_reminders(const cJSON *args)
{
    (void)args;
    char s[96];
    cJSON *o = cJSON_CreateObject(), *list;
    if (day_today()) {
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
    return tool_print(o);
}

static char *update_reminder(const cJSON *args)
{
    char *err = NULL, text[REMINDER_TEXT];
    int i = pick_reminder(args, &err);
    if (i < 0) return err;
    reminder_t r = reminder[i];
    bool renamed = text_arg(args, text, sizeof(text));
    if (bool_arg(args, "wake_up", &r.wake) == ARG_BAD) return tool_fail("wake_up phải là true hoặc false.");
    if ((err = when_arg(args, &r, false))) return err;
    if (renamed) strcpy(r.text, text);
    if (!renamed && r.wake == reminder[i].wake && r.at == reminder[i].at && r.days == reminder[i].days && r.clock == reminder[i].clock) return tool_fail("Cần text, in_minutes, time, date, repeat hoặc wake_up khác với hiện tại.");
    if (r.at > time(NULL)) r.ringing = false;
    return describe_reminder(reminder_put(i, r));
}

static char *cancel_reminder(const cJSON *args)
{
    char *err = NULL, text[REMINDER_TEXT];
    bool all = false, once = false;
    int n = 0;
    if (bool_arg(args, "all", &all) == ARG_BAD || bool_arg(args, "next_only", &once) == ARG_BAD) return tool_fail("all, next_only phải là true hoặc false.");
    if (all && once) return tool_fail("Chỉ dùng một trong hai: all hoặc next_only.");
    if (all) {
        for (int i = reminder_count - 1; i >= 0; i--) {
            if (reminder[i].gone) reminder_remove(i);
            else if (reminder_cancel(i)) n++;
            else return tool_fail("Panel không lưu được, mới bỏ được %d lời nhắc.", n);
        }
        return n ? tool_say("Đã bỏ %d lời nhắc.", n) : tool_fail("Panel chưa có lời nhắc nào.");
    }
    int i = pick_reminder(args, &err);
    if (i < 0) return err;
    if (once && !reminder[i].days) return tool_fail("Lời nhắc này chỉ nhắc một lần. Muốn bỏ thì gọi lại không có next_only.");
    if (once) return describe_reminder(reminder_skip(i));
    strcpy(text, reminder[i].text);
    if (!reminder_cancel(i)) return tool_fail("Panel không lưu được, lời nhắc \"%s\" vẫn còn.", text);
    return tool_say("Đã bỏ lời nhắc \"%s\".", text);
}

#define REMINDER_WHEN INT("in_minutes", 1, 527040) "," STR("time", "24-hour HH:MM.") "," \
    STR("date", "today, tomorrow, mon..sun, or YYYY-MM-DD. Not with repeat.") "," STR("repeat", "none, daily, weekdays, or days such as mon,thu.") "," \
    "\"wake_up\":{\"type\":\"boolean\",\"description\":\"true for an alarm clock that wakes the user.\"}"

const tool_t TOOL_REMINDER[] = {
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
    { 0 }
};
