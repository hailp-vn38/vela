/* Nhật ký sự kiện wpa_supplicant (theo dõi rớt mạng).
 * Luồng riêng gắn vào ctrl socket /var/run/wpa_supplicant/wlan0 (ATTACH) và ghi mọi sự kiện đáng chú ý kèm
 * giờ vào /tmp/wifi_events.log: CONNECTED, DISCONNECTED (có reason=, locally_generated=), ASSOC-REJECT,
 * SSID-TEMP-DISABLED, NETWORK-NOT-FOUND, "Trying to associate"... Bỏ các dòng quét (SCAN-*, BSS-*).
 * File > 256 KB thì đổi tên thành .1. wpa_supplicant khởi động lại thì tự gắn lại. */
#ifdef APP_BOARD
#include "wifi_radio.h"
#include <poll.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/un.h>
#include <time.h>
#include <unistd.h>

#define EV_LOG "/tmp/wifi_events.log"
static void ev_log(const char *txt)
{
    struct stat sb;
    if (stat(EV_LOG, &sb) == 0 && sb.st_size > 256 * 1024) rename(EV_LOG, EV_LOG ".1");
    FILE *f = fopen(EV_LOG, "a");
    if (!f) return;
    time_t now = time(NULL); struct tm tm; localtime_r(&now, &tm);
    fprintf(f, "%04d-%02d-%02d %02d:%02d:%02d %s\n", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min, tm.tm_sec, txt);
    fclose(f);
}
/* Quét thụ động (chỉ nghe beacon, không gửi probe request) rồi ghi các điểm phát thấy được.
 * Dùng khi rớt mạng để phân biệt: router tắt sóng (thụ động cũng không thấy) với router không trả lời
 * probe của bo (thụ động thấy, chủ động không thấy: band steering / chặn tạm client). */
static void ev_passive_scan(const char *why)
{
    static char out[8192];
    char *argv[] = { "iw", "dev", "wlan0", "scan", "passive", NULL };
    int rc = -1;
    for (int t = 0; t < 4 && rc != 0; t++) {           /* wpa_supplicant đang quét thì "busy": thử lại */
        rc = wifi_run(argv, out, sizeof(out));
        if (rc != 0) sleep(2);
    }
    char line[600];
    if (rc != 0) { snprintf(line, sizeof(line), "    quét thụ động (%s): lỗi %d", why, rc); ev_log(line); return; }
    int k = snprintf(line, sizeof(line), "    quét thụ động (%s):", why);
    char bss[24] = "", ssid[40] = "";
    int sig = 0, freq = 0;
    for (char *p = out; p && *p; ) {
        char *nl = strchr(p, '\n'); if (nl) *nl = 0;
        if (!strncmp(p, "BSS ", 4)) {
            if (bss[0] && k < (int)sizeof(line) - 80) k += snprintf(line + k, sizeof(line) - k, " [%s %s %d %d]", ssid, bss + 9, freq, sig);
            snprintf(bss, sizeof(bss), "%.17s", p + 4); ssid[0] = 0; sig = freq = 0;
        } else if (strstr(p, "freq: ")) freq = atoi(strstr(p, "freq: ") + 6);
        else if (strstr(p, "signal: ")) sig = atoi(strstr(p, "signal: ") + 8);
        else if (strstr(p, "SSID: ") && !strstr(p, "SSID List")) snprintf(ssid, sizeof(ssid), "%.39s", strstr(p, "SSID: ") + 6);
        p = nl ? nl + 1 : NULL;
    }
    if (bss[0] && k < (int)sizeof(line) - 80) snprintf(line + k, sizeof(line) - k, " [%s %s %d %d]", ssid, bss + 9, freq, sig);
    ev_log(line);
}

static void *ev_thread(void *arg)
{
    (void)arg;
    for (;;) {
        int fd = socket(AF_UNIX, SOCK_DGRAM, 0);
        struct sockaddr_un me = { .sun_family = AF_UNIX }, to = { .sun_family = AF_UNIX };
        snprintf(me.sun_path, sizeof(me.sun_path), "/tmp/wpa_ctrl_ts_%d", (int)getpid());
        snprintf(to.sun_path, sizeof(to.sun_path), "/var/run/wpa_supplicant/wlan0");
        unlink(me.sun_path);
        if (fd < 0 || bind(fd, (struct sockaddr *)&me, sizeof(me)) || connect(fd, (struct sockaddr *)&to, sizeof(to))
            || send(fd, "ATTACH", 6, 0) != 6) {
            if (fd >= 0) close(fd);
            sleep(5);
            continue;
        }
        ev_log("--- đã gắn vào wpa_supplicant");
        ev_passive_scan("mốc lúc gắn");
        int silent = 0;
        for (;;) {
            struct pollfd p = { .fd = fd, .events = POLLIN };
            int r = poll(&p, 1, 10000);
            if (r < 0) break;
            if (r == 0) {                                  /* 10 s im lặng: PING, 3 lần không trả lời -> gắn lại */
                if (send(fd, "PING", 4, 0) != 4 || ++silent > 3) break;
                continue;
            }
            char b[512];
            ssize_t n = recv(fd, b, sizeof(b) - 1, 0);
            if (n <= 0) break;
            b[n] = 0; silent = 0;
            while (n > 0 && (b[n - 1] == '\n' || b[n - 1] == ' ')) b[--n] = 0;
            if (!strcmp(b, "OK") || !strcmp(b, "PONG")) continue;
            if (strstr(b, "CTRL-EVENT-SCAN-") || strstr(b, "CTRL-EVENT-BSS-") || strstr(b, "WPS-AP-AVAILABLE")) continue;
            ev_log(b);
            /* rớt mạng: quét thụ động ngay; lần NETWORK-NOT-FOUND đầu tiên sau đó quét thêm lần nữa */
            static bool after_disc;
            if (strstr(b, "CTRL-EVENT-DISCONNECTED")) { after_disc = true; ev_passive_scan("ngay sau khi rớt"); }
            else if (after_disc && strstr(b, "CTRL-EVENT-NETWORK-NOT-FOUND")) { after_disc = false; ev_passive_scan("không tìm thấy mạng"); }
            else if (strstr(b, "CTRL-EVENT-CONNECTED")) after_disc = false;
        }
        ev_log("--- mất liên lạc với wpa_supplicant, gắn lại");
        close(fd);
        unlink(me.sun_path);
        sleep(2);
    }
    return NULL;
}

void wifi_events_start(void)
{
    pthread_t t;
    if (pthread_create(&t, NULL, ev_thread, NULL) == 0) pthread_detach(t);
}
#endif
