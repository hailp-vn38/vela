#include "countdown.h"
#include <stdio.h>
#include <string.h>

static int fails;
#define CHECK(c) do { if (!(c)) { printf("FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); fails++; } } while (0)

static void pass(int s) { for (int i = 0; i < COUNTDOWNS; i++) countdown[i].end -= s * 1000; }   /* giả như đã trôi s giây */

int main(void)
{
    char t[80];
    CHECK(countdown_next() == -1 && countdown_count() == 0 && countdown_left(0) == 0);
    countdown_text(-1, t, sizeof(t));
    CHECK(!t[0]);

    CHECK(countdown_start(600, "Luộc trứng") == 0 && countdown_start(5025, "Giặt đồ") == 1);
    CHECK(countdown_next() == 0 && countdown_left(0) == 600);
    countdown_text(1, t, sizeof(t));
    CHECK(!strcmp(t, "1:23:45"));
    countdown_name(0, t, sizeof(t));
    CHECK(!strcmp(t, "Luộc trứng +1"));

    pass(128);
    countdown_text(0, t, sizeof(t));
    CHECK(!strcmp(t, "07:52"));
    countdown_hold(0);                        /* tạm dừng: không trôi nữa, và nhường chỗ cho cái đang chạy */
    pass(300);
    CHECK(countdown_left(0) == 472 && countdown_next() == 1);
    countdown_set(0, 540);                    /* thêm lúc đang dừng */
    CHECK(countdown_left(0) == 540 && countdown[0].total == 668);
    countdown_hold(0);
    CHECK(countdown_left(0) == 540 && countdown_next() == 0);
    countdown_set(0, 60);
    CHECK(countdown_left(0) == 60 && countdown[0].total == 188);

    CHECK(countdown_start(60, "Ba") == 2 && countdown_start(60, "Bốn") == -1 && countdown_count() == 3);
    pass(60);
    CHECK(countdown_left(0) == 0);
    countdown_hold(0);
    CHECK(countdown_left(0) == 0 && !countdown[0].held);
    countdown[0].on = false;
    CHECK(countdown_start(60, "Lại") == 0);   /* dùng lại chỗ trống */
    printf(fails ? "countdown: %d lỗi\n" : "countdown: ok\n", fails);
    return fails != 0;
}
