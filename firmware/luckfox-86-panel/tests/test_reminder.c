#include "reminder.h"
#include "lunar.h"
#include "storage.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

static int fails;
#define CHECK(c) do { if (!(c)) { printf("FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); fails++; } } while (0)

static time_t when(int day, int hour, int min)               /* ngày trong tháng 12/2026 */
{
    struct tm tm = { .tm_year = 126, .tm_mon = 11, .tm_mday = day, .tm_hour = hour, .tm_min = min, .tm_isdst = -1 };
    return mktime(&tm);
}

static const char *say(void (*f)(time_t, time_t, char *, size_t), time_t at, time_t now)
{
    static char t[64];
    f(at, now, t, sizeof(t));
    return t;
}

static const char *every(int days)
{
    static char t[32];
    reminder_repeat(days, t, sizeof(t));
    return t;
}

static void forget_all(void) { while (reminder_count) reminder_remove(0); }

static void repeats(void)
{
    time_t now = when(22, 17, 13);            /* thứ ba */
    CHECK(!strcmp(every(0), "") && !strcmp(every(EVERY_DAY), "hằng ngày") && !strcmp(every(31), "T2 đến T6"));
    CHECK(!strcmp(every(63), "trừ CN") && !strcmp(every(9), "T2 T5") && !strcmp(every(64), "CN"));
    reminder_t r = { .days = EVERY_DAY, .clock = 18 * 60 };
    CHECK(reminder_after(&r, now) == when(22, 18, 0));
    CHECK(reminder_after(&r, when(22, 18, 0)) == when(23, 18, 0));
    r.days = 1 << 1;                          /* thứ ba: hôm nay còn kịp, hết giờ thì tuần sau */
    CHECK(reminder_after(&r, now) == when(22, 18, 0) && reminder_after(&r, when(22, 18, 0)) == when(29, 18, 0));

    CHECK(reminder_add(when(20, 18, 0), EVERY_DAY, false, "Uống thuốc") == 0);
    CHECK(!reminder_due(0, when(20, 17, 59)));
    CHECK(reminder_due(0, now) && reminder[0].at == when(21, 18, 0));       /* lỡ hai lần: chỉ reo lần gần nhất */
    CHECK(!reminder_due(0, now) && !reminder_next());                       /* đang reo thì không reo lại */
    CHECK(reminder_due(0, when(22, 18, 0)) && reminder[0].at == when(22, 18, 0));     /* chưa ai tắt mà tới lần sau */
    forget_all();

    /* các hàm dưới đây lấy giờ thật */
    now = time(NULL);
    int i = reminder_add(now - 60, EVERY_DAY, false, "Uống thuốc"), id = reminder[i].id;
    reminder_done(id);                        /* chưa reo thì không làm gì */
    CHECK(reminder[0].at == now - 60);
    CHECK(reminder_due(0, now));
    reminder_done(id);
    CHECK(reminder_count == 1 && !reminder[0].ringing && reminder[0].at > now + 80000 && reminder[0].at < now + 90000);
    time_t next = reminder[0].at;
    reminder_postpone(0, 900);
    CHECK(reminder_skip(0) == 0 && reminder[0].at > next + 80000);          /* lùi rồi bỏ: không quay lại giờ của hôm đó */
    forget_all();
    id = reminder[reminder_add(now, 0, false, "Mang ô")].id;
    CHECK(reminder_due(0, now));
    reminder_snooze(id, 600);
    CHECK(reminder[0].at >= now + 600 && reminder_next() == &reminder[0]);
    reminder_done(id);
    CHECK(reminder_count == 1);
    CHECK(reminder_due(0, now + 700));
    reminder_done(id);
    CHECK(!reminder_count);
}

static void saving(void)
{
    char tmp[512], s[256];
    reminder_load();
    CHECK(!reminder_count);
    reminder_add(when(23, 7, 0), 0, false, "Nói \"alô\" \\ mẹ");
    reminder_add(when(22, 18, 0), 9, true, "Uống thuốc");
    int id = reminder[0].id;
    CHECK(reminder_due(0, when(22, 18, 0)));
    reminder_count = 0;                       /* mất điện khi đang reo */
    reminder_load();
    CHECK(reminder_count == 2 && reminder[0].id == id && reminder[0].days == 9 && reminder[0].clock == 18 * 60 && !reminder[0].ringing);
    CHECK(reminder[0].wake && !reminder[1].wake);
    CHECK(reminder[1].at == when(23, 7, 0) && !strcmp(reminder[1].text, "Nói \"alô\" \\ mẹ"));

    snprintf(tmp, sizeof(tmp), "%s/.vela_reminders.tmp", getenv("HOME"));
    CHECK(!mkdir(tmp, 0700));                 /* chặn chỗ ghi */
    CHECK(reminder_add(when(23, 8, 0), 0, false, "x") == -2 && reminder_count == 2);
    CHECK(!reminder_cancel(0) && reminder_count == 2 && reminder[0].id == id && reminder[0].days == 9);
    reminder_remove(1);
    CHECK(!reminder_saved);
    rmdir(tmp);
    char worst[REMINDER_TEXT] = "";
    memset(worst, '"', sizeof(worst) - 1);
    while (reminder_count < REMINDERS) reminder_add(when(23, 7, 0), EVERY_DAY, false, worst);
    CHECK(reminder_saved);
    reminder_count = 0;
    reminder_load();
    CHECK(reminder_count == REMINDERS && !strcmp(reminder[15].text, worst));
    int last = reminder[15].id;
    forget_all();
    store_get_str("reminders", s, sizeof(s));
    CHECK(!strcmp(s, "[]"));
    CHECK(reminder[reminder_add(when(23, 7, 0), 0, false, "x")].id > last);
    forget_all();
    store_set_str("reminders", "[{\"id\":1,\"at\":5,\"days\":200,\"clock\":0,\"text\":\"x\"},3");
    reminder_load();
    CHECK(!reminder_count);
}

/* Giọng nói và trang web dùng chung các luật này */
static void once(void)
{
    time_t now = when(22, 17, 13);
    int today = day_of(now);
    CHECK(reminder_parse_clock("07:30") == 450 && reminder_parse_clock("24:00") == -1 && reminder_parse_clock("07:00:00") == -1 && reminder_parse_clock("x") == -1);
    CHECK(reminder_at(0, 18 * 60, now) == when(22, 18, 0) && reminder_at(0, 7 * 60, now) == when(23, 7, 0) && reminder_at(0, 17 * 60 + 13, now) == when(23, 17, 13));
    CHECK(reminder_at(today, 7 * 60, now) == 0 && reminder_at(today + 1, 7 * 60, now) == when(23, 7, 0));
    CHECK(reminder_at(day_parse("2037-12-31"), 0, now) > now && reminder_at(day_parse("2038-01-01"), 0, now) == -1);
    CHECK(day_parse("2026-12-22") == today && day_parse("2026-02-31") == -1 && !day_parse("22/12/2026") && !day_parse("2026-13-01"));
}

int main(void)
{
    setenv("TZ", "ICT-7", 1);
    tzset();
    time_t now = when(22, 17, 13);
    CHECK(!reminder_next());

    CHECK(!strcmp(say(reminder_day, when(22, 23, 59), now), ""));
    CHECK(!strcmp(say(reminder_day, when(23, 0, 0), now), "Mai"));
    CHECK(!strcmp(say(reminder_day, when(25, 14, 0), now), "T6 25/12"));
    CHECK(!strcmp(say(reminder_day, when(28, 23, 0), now), "T2 28/12"));
    CHECK(!strcmp(say(reminder_day, when(29, 0, 0), now), "29/12"));
    CHECK(!strcmp(say(reminder_when, when(22, 18, 0), now), "18:00"));
    CHECK(!strcmp(say(reminder_when, when(23, 7, 0), now), "Mai 07:00"));
    CHECK(!strcmp(say(reminder_when, when(25, 14, 0), now), "T6 25/12"));
    CHECK(!strcmp(say(reminder_left, when(22, 18, 0), now + 30), "còn 47 phút"));
    CHECK(!strcmp(say(reminder_left, when(22, 20, 30), now), "còn 3 giờ 17 phút"));
    CHECK(!strcmp(say(reminder_left, when(22, 19, 13), now), "còn 2 giờ"));
    CHECK(!strcmp(say(reminder_left, now + 5, now), "sắp đến giờ"));
    CHECK(!strcmp(say(reminder_left, when(23, 7, 0), now), ""));

    CHECK(reminder_add(when(23, 7, 0), 0, false, "Mang ô") == 0);
    CHECK(reminder_add(when(22, 18, 0), 0, false, "Uống thuốc") == 0);
    CHECK(reminder_add(when(22, 18, 10), 0, false, "Gọi cho mẹ") == 1);
    CHECK(!strcmp(reminder_next()->text, "Uống thuốc"));
    CHECK(reminder_postpone(0, 900) == 1);    /* lùi quá cái sau thì đổi chỗ */
    CHECK(!strcmp(reminder_next()->text, "Gọi cho mẹ") && reminder[1].at == when(22, 18, 15));
    reminder_hide(0, 1);                      /* vừa bỏ: chưa xóa nhưng không còn là cái kế tiếp */
    CHECK(reminder_count == 3 && !strcmp(reminder_next()->text, "Uống thuốc"));
    reminder_remove(0);
    CHECK(reminder_count == 2 && !strcmp(reminder[1].text, "Mang ô"));

    char big[301] = "";
    for (int i = 0; i < 100; i++) strcat(big, "ố");           /* 3 byte mỗi chữ, 127 không chia hết cho 3 */
    CHECK(reminder_add(now, 0, false, big) == 0 && strlen(reminder[0].text) == 126);
    while (reminder_count < REMINDERS) reminder_add(now, 0, false, "x");
    CHECK(reminder_add(now, 0, false, "x") == -1);
    forget_all();
    repeats();
    once();
    saving();
    printf(fails ? "reminder: %d lỗi\n" : "reminder: ok\n", fails);
    return fails != 0;
}
