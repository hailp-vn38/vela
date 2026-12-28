#include "quiet.h"
#include "storage.h"
#include <stdatomic.h>


static atomic_int until;                      /* chọn bằng tay, có hiệu lực trước mốc này: > 0 im tới mốc, < 0 không im tới mốc |until| */
static atomic_bool nightly;
static atomic_int from = 22 * 60, to = 6 * 60;      /* phút trong ngày */

void quiet_init(void)
{
    until = store_get_int("quiet_until", 0);
    nightly = store_get_int("quiet_nightly", 0) != 0;
    from = store_get_int("quiet_from", 22 * 60);
    to = store_get_int("quiet_to", 6 * 60);
}

static struct tm local(time_t t) { struct tm tm; localtime_r(&t, &tm); return tm; }

static bool night(time_t t)
{
    struct tm tm = local(t);
    int m = tm.tm_hour * 60 + tm.tm_min, a = from, b = to;
    return tm.tm_year + 1900 >= 2024 && (a < b ? m >= a && m < b : m >= a || m < b);      /* chưa có giờ NTP/RTC thì không tính là đêm */
}

static time_t morning(time_t t)               /* giờ kết thúc kế tiếp */
{
    struct tm tm = local(t);
    int b = to;
    tm.tm_mday += tm.tm_hour * 60 + tm.tm_min >= b;
    tm.tm_hour = b / 60;
    tm.tm_min = b % 60;
    tm.tm_sec = 0;
    tm.tm_isdst = -1;
    return mktime(&tm);
}

bool quiet_at(time_t t)
{
    int u = until;
    if (t < (u < 0 ? -u : u)) return u > 0;
    return nightly && night(t);
}

bool quiet_on(void) { return quiet_at(time(NULL)); }

time_t quiet_end(time_t now)
{
    int u = until;
    time_t end = u > now ? u : now;
    return nightly && night(end) ? morning(end) : end;
}

static void set_until(time_t t) { until = (int)t; store_set_int("quiet_until", (int)t); }

bool quiet_set(bool on, int minutes, time_t now)
{
    if (local(now).tm_year + 1900 < 2024) return false;
    if (on) set_until(minutes ? now + minutes * 60 : morning(now));
    else set_until(nightly && night(now) ? -morning(now) : 0);
    return true;
}

bool quiet_nightly(void) { return nightly; }

void quiet_set_nightly(bool on)
{
    nightly = on;
    store_set_int("quiet_nightly", on);
    if (until < 0) set_until(0);              /* lần tắt giữa đêm trước đó không còn nghĩa */
}

void quiet_hours(int *a, int *b) { *a = from; *b = to; }

void quiet_set_hours(int a, int b)
{
    if (a == b || (a == from && b == to)) return;
    from = a;
    to = b;
    store_set_int("quiet_from", a);
    store_set_int("quiet_to", b);
    if (until < 0) set_until(0);              /* như trên: mốc cũ tính theo giờ cũ */
}
