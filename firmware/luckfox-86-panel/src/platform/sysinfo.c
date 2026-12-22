#include "sysinfo.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <arpa/inet.h>
#include <ifaddrs.h>
#include <netinet/in.h>

void sysinfo_init(void)
{
#ifdef APP_BOARD
    /* Binary glibc liên kết tĩnh không đọc /etc/TZ như uClibc của bo,
     * nên tự đọc chuỗi POSIX (ví dụ "ICT-7") rồi đặt vào biến TZ. */
    if (!getenv("TZ")) {
        FILE *f = fopen("/etc/TZ", "r");
        char tz[64] = "";
        if (f) {
            if (fgets(tz, sizeof(tz), f)) tz[strcspn(tz, "\r\n")] = 0;
            fclose(f);
        }
        setenv("TZ", tz[0] ? tz : "ICT-7", 1);
    }
#endif
    tzset();
}

int sysinfo_ip(const char *ifname, char *out, int len)
{
    struct ifaddrs *ifa, *i;
    int ok = 0;
    if (getifaddrs(&ifa) != 0) return 0;
    for (i = ifa; i; i = i->ifa_next) {
        if (!i->ifa_addr || i->ifa_addr->sa_family != AF_INET) continue;
        if (strcmp(i->ifa_name, ifname) != 0) continue;
        inet_ntop(AF_INET, &((struct sockaddr_in *)i->ifa_addr)->sin_addr, out, (socklen_t)len);
        ok = 1;
        break;
    }
    freeifaddrs(ifa);
    return ok;
}
