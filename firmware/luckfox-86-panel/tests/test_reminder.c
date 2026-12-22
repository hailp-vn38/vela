#include "reminder.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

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

    CHECK(reminder_add(when(23, 7, 0), "Mang ô") == 0);
    CHECK(reminder_add(when(22, 18, 0), "Uống thuốc") == 0);
    CHECK(reminder_add(when(22, 18, 10), "Gọi cho mẹ") == 1);
    CHECK(!strcmp(reminder_next()->text, "Uống thuốc"));
    CHECK(reminder_postpone(0, 900) == 1);    /* lùi quá cái sau thì đổi chỗ */
    CHECK(!strcmp(reminder_next()->text, "Gọi cho mẹ") && reminder[1].at == when(22, 18, 15));
    reminder[0].gone = 1;                     /* vừa bỏ: chưa xóa nhưng không còn là cái kế tiếp */
    CHECK(reminder_count == 3 && !strcmp(reminder_next()->text, "Uống thuốc"));
    reminder_remove(0);
    CHECK(reminder_count == 2 && !strcmp(reminder[1].text, "Mang ô"));

    char big[301] = "";
    for (int i = 0; i < 100; i++) strcat(big, "ố");           /* 3 byte mỗi chữ, 127 không chia hết cho 3 */
    CHECK(reminder_add(now, big) == 0 && strlen(reminder[0].text) == 126);
    while (reminder_count < REMINDERS) reminder_add(now, "x");
    CHECK(reminder_add(now, "x") == -1);
    printf(fails ? "reminder: %d lỗi\n" : "reminder: ok\n", fails);
    return fails != 0;
}
