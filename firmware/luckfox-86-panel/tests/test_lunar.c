#include "lunar.h"
#include <stdio.h>
#include <string.h>

static int fails;
#define CHECK(c) do { if (!(c)) { printf("FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); fails++; } } while (0)

static bool is(int y, int m, int d, int ld, int lm, int ly, bool leap)
{
    date_t l = day_lunar(day_number(y, m, d));
    return l.d == ld && l.m == lm && l.y == ly && l.leap == leap;
}

static const char *note(int y, int m, int d, int today)
{
    static char t[80];
    int day = day_number(y, m, d);
    day_note(day, day + today, t, sizeof(t));
    return t;
}

int main(void)
{
    /* Mùng 1 Tết đã biết, gồm các năm lệch lịch Trung Quốc: 1968, 1985, 2007, 2030 */
    static const int TET[][3] = { { 1968, 1, 29 }, { 1985, 1, 21 }, { 2007, 2, 17 }, { 2023, 1, 22 }, { 2024, 2, 10 },
                                  { 2025, 1, 29 }, { 2026, 2, 17 }, { 2027, 2, 6 }, { 2030, 2, 2 } };
    for (size_t i = 0; i < sizeof(TET) / sizeof(TET[0]); i++) {
        CHECK(is(TET[i][0], TET[i][1], TET[i][2], 1, 1, TET[i][0], false));
        CHECK(day_tet(day_number(TET[i][0], 1, 1)) == day_number(TET[i][0], TET[i][1], TET[i][2]));
    }
    CHECK(is(2023, 3, 22, 1, 2, 2023, true));                     /* tháng nhuận */
    CHECK(is(2025, 7, 25, 1, 6, 2025, true));
    CHECK(is(2025, 8, 23, 1, 7, 2025, false));
    CHECK(is(2026, 12, 22, 14, 11, 2026, false));

    int last = day_number(2099, 12, 1);                           /* mỗi ngày hoặc tăng một, hoặc về mùng một sau 29-30 ngày */
    date_t was = day_lunar(day_number(1901, 1, 1));
    for (int j = day_number(1901, 1, 2); j < last; j++) {
        date_t s = day_solar(j), l = day_lunar(j);
        CHECK(day_number(s.y, s.m, s.d) == j);
        CHECK(l.d == was.d + 1 || (l.d == 1 && was.d >= 29));
        CHECK(l.d <= 30 && (l.d == 1 || (l.m == was.m && l.leap == was.leap)));
        CHECK(l.d > 1 || l.leap ? l.m == was.m : l.m == was.m % 12 + 1);
        was = l;
    }
    CHECK(day_number(2026, 12, 22) % 7 == 1);                     /* thứ ba */

    char t[48];
    lunar_year_name(2026, t, sizeof(t));
    CHECK(!strcmp(t, "Bính Ngọ"));
    lunar_day_name(day_number(2024, 2, 10), t, sizeof(t));
    CHECK(!strcmp(t, "Giáp Thìn"));
    CHECK(day_event(day_number(2027, 2, 5), t, sizeof(t)) == DAY_OFF && !strcmp(t, "Giao thừa"));
    CHECK(day_event(day_number(2026, 4, 26), t, sizeof(t)) == DAY_OFF && !strcmp(t, "Giỗ Tổ Hùng Vương"));
    CHECK(day_event(day_number(2025, 8, 8), t, sizeof(t)) == DAY_MOON);      /* rằm tháng Sáu nhuận */
    CHECK(!strcmp(note(2026, 12, 22, 0), "Mai là rằm"));
    CHECK(!strcmp(note(2026, 12, 22, 5), "Hôm sau là rằm"));
    CHECK(!strcmp(note(2026, 12, 23, 0), "Rằm tháng Mười một"));
    CHECK(!strcmp(note(2027, 2, 3, 0), "Giao thừa sau 2 ngày"));
    CHECK(!strcmp(note(2026, 12, 13, 0), "Tết Đinh Mùi còn 55 ngày"));
    CHECK(!strcmp(note(2026, 12, 8, 0), "Mai là mùng một"));
    if (!fails) printf("lunar ok\n");
    return fails != 0;
}
