/* Đổi ngôn ngữ giao diện. Chạy với HOME là thư mục tạm */
#include "lang.h"
#include "briefing.h"
#include "lunar.h"
#include "reminder.h"
#include "storage.h"
#include <stdio.h>
#include <string.h>

static int fails;
#define CHECK(c) do { if (!(c)) { printf("FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); fails++; } } while (0)

static const char *note(int y, int m, int d)
{
    static char t[80];
    int day = day_number(y, m, d);
    day_note(day, day, t, sizeof(t));
    return t;
}

int main(void)
{
    char s[1024];
    CHECK(lang_get() == LANG_VI && !strcmp(tr("Cài đặt"), "Cài đặt"));
    lang_set(LANG_EN);
    CHECK(lang_get() == LANG_EN && store_get_int("language", LANG_VI) == LANG_EN);
    CHECK(!strcmp(tr("Cài đặt"), "Settings") && !strcmp(tr("chữ lạ"), "chữ lạ"));
    CHECK(!strcmp(tr_n("%d ảnh", 1), "%d photo") && !strcmp(tr_n("%d ảnh", 2), "%d photos"));
    CHECK(!strcmp(note(2026, 2, 17), "Lunar New Year"));
    CHECK(!strcmp(note(2026, 12, 24), "Tomorrow: Christmas"));
    lunar_year_name(2026, s, sizeof(s));
    CHECK(!strcmp(s, "Fire Horse"));
    reminder_repeat(31, s, sizeof(s));
    CHECK(!strcmp(s, "Mon to Fri"));
    struct tm tm = { .tm_year = 126, .tm_mon = 11, .tm_mday = 28, .tm_hour = 7, .tm_isdst = -1 };
    briefing_text(mktime(&tm), "", NULL, 0, s, sizeof(s));
    CHECK(!strcmp(s, "Good morning! Today is Monday, 28 December. Day 20, lunar month 11. You have no tasks today. Have a great day!"));
    if (fails) puts(s);
    lang_set(LANG_VI);
    CHECK(!strcmp(tr("Cài đặt"), "Cài đặt") && !strcmp(note(2026, 12, 24), "Mai là Giáng sinh"));
    if (!fails) puts("lang: ok");
    return fails != 0;
}
