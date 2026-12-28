/* Cho bản sim thấy giờ khác lúc chụp ảnh tài liệu: GIO=<giây Unix> là giờ lúc mở, sau đó chạy như thường; GIO_NHAY=<a>:<b>: a giây sau thì nhảy thêm b giây. Chỉ thay time();
 * các chỗ chờ có hẹn giờ dùng clock_gettime() nên không bị ảnh hưởng. chup-sim.sh tự dịch và nạp bằng DYLD_INSERT_LIBRARIES */
#include <stdio.h>
#include <stdlib.h>
#include <sys/time.h>
#include <time.h>

static time_t fake(time_t *out)
{
    static time_t shift, start;
    int after, jump;
    struct timeval tv;
    gettimeofday(&tv, NULL);
    const char *at = getenv("GIO");
    if (!start) { start = tv.tv_sec; shift = at ? atol(at) - start : 0; }
    time_t t = tv.tv_sec + shift;
    const char *leap = getenv("GIO_NHAY");
    if (leap && sscanf(leap, "%d:%d", &after, &jump) == 2 && tv.tv_sec - start >= after) t += jump;
    if (out) *out = t;
    return t;
}

__attribute__((used, section("__DATA,__interpose"))) static const struct { const void *new, *old; } SWAP = { (const void *)fake, (const void *)time };
