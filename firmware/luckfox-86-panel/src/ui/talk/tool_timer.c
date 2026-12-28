/* Tool hẹn giờ, và tắt chuông đang reo */
#include "tool.h"
#include "alert.h"
#include "answer.h"
#include "countdown.h"
#include "lang.h"
#include "reminder.h"
#include "utf8.h"
#include <stdio.h>

static const char *unsaved(void) { return reminder_saved ? "" : TOOL_UNSAVED; }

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
    char list[TOOL_TEXT - 64] = "";
    int id = 0;
    arg_t a = int_arg(args, "id", 1, COUNTDOWNS, &id);
    add_timers(list, sizeof(list));
    if (a == ARG_BAD) *err = tool_fail("id phải là số nguyên từ 1 đến %d.", COUNTDOWNS);
    else if (!countdown_count()) *err = tool_fail("Không có hẹn giờ nào đang đếm.");
    else if (a == ARG_NONE && countdown_count() > 1) *err = tool_fail("Có %d hẹn giờ, cần id: %s.", countdown_count(), list);
    else if (a == ARG_NONE) return countdown_next();
    else if (!countdown[id - 1].on) *err = tool_fail("Không có hẹn giờ %d. Đang có: %s.", id, list);
    else return id - 1;
    return -1;
}

static char *describe_timer(int i)
{
    char left[16];
    countdown_text(i, left, sizeof(left));
    return tool_say("Hẹn giờ %d \"%s\" %s %s.", i + 1, countdown[i].text, countdown[i].held ? "đang dừng, còn" : "còn", left);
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
    char name[sizeof(countdown[0].text)] = "", list[TOOL_TEXT - 64] = "";
    int seconds = 0;
    if (int_arg(args, "seconds", 1, COUNTDOWN_MAX, &seconds) != ARG_OK) return tool_fail("seconds phải là số nguyên từ 1 đến %d (3 giờ).", COUNTDOWN_MAX);
    int i = countdown_start(seconds, utf8_clean(name, sizeof(name), str_arg(args, "name")) ? name : tr("Hẹn giờ"));
    if (i < 0) {
        add_timers(list, sizeof(list));
        return tool_fail("Đã đủ %d hẹn giờ: %s.", COUNTDOWNS, list);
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
    if (a == ARG_BAD || p == ARG_BAD) return tool_fail("add_seconds phải là số nguyên, paused phải là true hoặc false.");
    if (a == ARG_NONE && p == ARG_NONE) return tool_fail("Cần add_seconds hoặc paused.");
    int i = pick_timer(args, &err);
    if (i < 0) return err;
    int left = countdown_left(i), from = left * 100 / countdown[i].total;
    if (a == ARG_OK && (left + add < 1 || left + add > COUNTDOWN_MAX)) return tool_fail("Hẹn giờ còn %d giây, chỉ đổi được trong khoảng 1 giây đến 3 giờ.", left);
    if (a == ARG_OK) countdown_set(i, left + add);
    if (p == ARG_OK && paused != (countdown[i].held != 0)) countdown_hold(i);
    show_timer(i, from);
    return describe_timer(i);
}

static char *cancel_timer(const cJSON *args)
{
    char *err = NULL;
    bool all = false;
    if (bool_arg(args, "all", &all) == ARG_BAD) return tool_fail("all phải là true hoặc false.");
    int n = countdown_count();
    if (all && n) {
        for (int i = 0; i < COUNTDOWNS; i++) countdown_cancel(i);
        return tool_say("Đã hủy %d hẹn giờ.", n);
    }
    int i = pick_timer(args, &err);
    if (i < 0) return err;
    countdown_cancel(i);
    return tool_say("Đã hủy hẹn giờ %d \"%s\".", i + 1, countdown[i].text);
}

static char *dismiss_alert(const cJSON *args)
{
    const char *at, *text;
    char name[256] = "";
    bool count;
    int minutes = 0;
    arg_t later = int_arg(args, "snooze_minutes", 1, COUNTDOWN_MAX / 60, &minutes);
    if (later == ARG_BAD) return tool_fail("snooze_minutes phải là số nguyên từ 1 đến %d.", COUNTDOWN_MAX / 60);
    if (!alert_active()) return tool_fail("Không có chuông nào đang hiện.");
    alert_get(&at, &text, &count);
    utf8_append(name, sizeof(name), text);
    if (later == ARG_OK) {
        if (!alert_snooze(minutes)) return tool_fail("Đã đủ %d hẹn giờ, chưa hẹn lại được. Chuông vẫn đang hiện.", COUNTDOWNS);
        return tool_say("Sẽ nhắc lại \"%s\" sau %d phút.%s", name, minutes, unsaved());
    }
    alert_close();
    return tool_say("Đã tắt chuông \"%s\".%s", name, alert_active() ? " Còn chuông khác chưa xem." : "");
}

const tool_t TOOL_TIMER[] = {
    { "self.timer.start",
      "Start a countdown on the panel, up to 3 hours, at most 3 at once. For \"in 10 minutes\" or \"time my eggs\". Not for a clock time or a date: use `self.reminder.create`.",
      NEEDS("seconds", INT("seconds", 1, 10800) "," STR("name", "What the timer is for, in the user's words. Omit if they did not say.")), start_timer },
    { "self.timer.update",
      "Add or remove time (`add_seconds`, may be negative), pause or resume a running timer. Omit `id` when only one timer exists.",
      OBJECT(INT("id", 1, 3) "," INT("add_seconds", -10800, 10800) "," BOOL("paused")), update_timer },
    { "self.timer.cancel",
      "Cancel a running timer, or all of them. Omit `id` when only one timer exists. To stop one that is already ringing, use `self.alert.dismiss`.",
      OBJECT(INT("id", 1, 3) "," BOOL("all")), cancel_timer },
    { "self.alert.dismiss",
      "Stop the timer or reminder alert that is showing now. For \"remind me again in 10 minutes\", pass `snooze_minutes`.",
      OBJECT(INT("snooze_minutes", 1, 180)), dismiss_alert },
    { 0 }
};
