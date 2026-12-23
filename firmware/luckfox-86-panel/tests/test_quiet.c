#include "quiet.h"
#include <stdio.h>
#include <stdlib.h>

static int fails;
#define CHECK(c) do { if (!(c)) { printf("FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); fails++; } } while (0)

static time_t at(int day, int hour, int min)
{
    struct tm tm = { .tm_year = 126, .tm_mon = 11, .tm_mday = day, .tm_hour = hour, .tm_min = min, .tm_isdst = -1 };
    return mktime(&tm);
}

int main(void)
{
    setenv("TZ", "Asia/Ho_Chi_Minh", 1);
    quiet_init();
    CHECK(!quiet_at(at(23, 23, 0)) && !quiet_nightly());

    /* bật bằng tay: tới 6 giờ kế tiếp */
    CHECK(quiet_set(true, 0, at(23, 14, 0)));
    CHECK(quiet_at(at(23, 14, 0)) && quiet_at(at(24, 5, 59)) && !quiet_at(at(24, 6, 0)));
    CHECK(quiet_end(at(23, 14, 0)) == at(24, 6, 0));
    quiet_init();                             /* khởi động lại vẫn nhớ */
    CHECK(quiet_at(at(23, 14, 0)));
    quiet_set(true, 0, at(24, 3, 0));
    CHECK(quiet_end(at(24, 3, 0)) == at(24, 6, 0));
    quiet_set(true, 0, at(24, 6, 0));
    CHECK(quiet_end(at(24, 6, 0)) == at(25, 6, 0));
    quiet_set(false, 0, at(24, 7, 0));
    CHECK(!quiet_at(at(24, 7, 0)));

    /* mỗi đêm */
    quiet_set_nightly(true);
    quiet_init();
    CHECK(quiet_nightly() && !quiet_at(at(23, 21, 59)) && quiet_at(at(23, 22, 0)) && quiet_at(at(24, 5, 59)) && !quiet_at(at(24, 6, 0)));
    CHECK(quiet_end(at(23, 23, 0)) == at(24, 6, 0));
    quiet_set(true, 120, at(23, 21, 0));      /* hết 2 tiếng thì đang đêm: im tiếp */
    CHECK(quiet_at(at(23, 21, 0)) && quiet_at(at(23, 23, 30)) && quiet_end(at(23, 21, 0)) == at(24, 6, 0));
    quiet_set(true, 30, at(23, 14, 0));
    CHECK(quiet_end(at(23, 14, 0)) == at(23, 14, 30) && !quiet_at(at(23, 14, 30)));

    /* tắt giữa đêm: chỉ bỏ đêm nay */
    quiet_set(false, 0, at(23, 23, 0));
    CHECK(!quiet_at(at(23, 23, 0)) && !quiet_at(at(24, 5, 0)) && quiet_at(at(24, 22, 0)));
    quiet_set_nightly(true);
    CHECK(quiet_at(at(23, 23, 0)));

    CHECK(!quiet_set(true, 0, 1000) && !quiet_at(1000));      /* chưa có giờ */
    printf(fails ? "quiet: %d lỗi\n" : "quiet: ok\n", fails);
    return fails != 0;
}
