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

int sysinfo_wifi_link(char *ssid, int len, int *dbm, float *tx_mbit)
{
#ifdef APP_SIM
    if (ssid) snprintf(ssid, (size_t)len, "MyWiFi");
    if (dbm) *dbm = -57;
    if (tx_mbit) *tx_mbit = 39;
    return 1;
#else
    /* /proc/net/wireless của driver AIC8800 không có dòng wlan0, nên hỏi `iw` (có sẵn trên bo) */
    static char c_ssid[40];
    static int c_dbm, c_ok;
    static float c_tx;
    static time_t c_at;
    time_t now = time(NULL);
    if (now - c_at >= 3 || now < c_at) {
        c_at = now; c_ok = 0; c_dbm = 0; c_tx = 0; c_ssid[0] = 0;
        FILE *p = popen("iw dev wlan0 link 2>/dev/null", "r");
        if (p) {
            char line[160];
            while (fgets(line, sizeof(line), p)) {
                char *q;
                if (!strncmp(line, "Connected", 9)) c_ok = 1;
                else if ((q = strstr(line, "SSID: "))) { snprintf(c_ssid, sizeof(c_ssid), "%s", q + 6); c_ssid[strcspn(c_ssid, "\r\n")] = 0; }
                else if ((q = strstr(line, "signal: "))) c_dbm = atoi(q + 8);
                else if ((q = strstr(line, "tx bitrate: "))) c_tx = (float)atof(q + 12);
            }
            pclose(p);
        }
    }
    if (ssid) snprintf(ssid, (size_t)len, "%s", c_ok ? c_ssid : "");
    if (dbm) *dbm = c_ok ? c_dbm : 0;
    if (tx_mbit) *tx_mbit = c_ok ? c_tx : 0;
    return c_ok;
#endif
}

int sysinfo_wifi_level(void)
{
    int dbm = 0;
    if (!sysinfo_wifi_link(NULL, 0, &dbm, NULL)) return -1;
    if (dbm == 0) return 2;
    return dbm > -60 ? 3 : dbm > -70 ? 2 : dbm > -80 ? 1 : 0;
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
