/* Wi-Fi trên bo qua wpa_cli (wpa_supplicant đọc /data/wpa_supplicant.conf, update_config=1).
 * wpa_cli được gọi bằng fork/exec với argv riêng (không qua shell) -> SSID/mật khẩu có ký tự lạ vẫn an toàn. */
#ifdef APP_BOARD
#include "wifi_radio.h"
#include "lang.h"
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/wait.h>
#include <unistd.h>

int wifi_run(char *const argv[], char *out, size_t cap)
{
    int fd[2];
    if (pipe2(fd, O_CLOEXEC)) return -1;                 /* arecord/aplay tạo cùng lúc không được giữ đầu ghi */
    pid_t p = fork();
    if (p < 0) { close(fd[0]); close(fd[1]); return -1; }
    if (p == 0) {
        dup2(fd[1], 1);
        int dn = open("/dev/null", 1); if (dn >= 0) dup2(dn, 2);
        execvp(argv[0], argv);
        _exit(127);
    }
    close(fd[1]);
    size_t n = 0; ssize_t r;
    while (out && n < cap - 1 && (r = read(fd[0], out + n, cap - 1 - n)) > 0) n += (size_t)r;
    if (out) out[n] = 0;
    char sink[256]; while (read(fd[0], sink, sizeof(sink)) > 0) {}
    close(fd[0]);
    int status = 0;
    waitpid(p, &status, 0);
    return WIFEXITED(status) ? WEXITSTATUS(status) : -1;
}

static int wpa(char *out, size_t cap, const char *a, const char *b, const char *c, const char *d)
{
    char *argv[] = { "wpa_cli", "-i", "wlan0", (char *)a, (char *)b, (char *)c, (char *)d, NULL };
    return wifi_run(argv, out, cap);
}

/* giải mã SSID wpa_cli in ra: \xNN, \\, \" (printf_encode) */
static void unescape(const char *s, char *o, size_t n)
{
    size_t k = 0;
    while (*s && k + 1 < n) {
        if (s[0] == '\\' && s[1] == 'x' && s[2] && s[3]) { char h[3] = { s[2], s[3], 0 }; o[k++] = (char)strtol(h, NULL, 16); s += 4; }
        else if (s[0] == '\\' && s[1]) { o[k++] = s[1]; s += 2; }
        else o[k++] = *s++;
    }
    o[k] = 0;
}

static void hex_of(const char *s, char *o, size_t n)
{
    size_t k = 0;
    for (; *s && k + 3 < n; s++) k += (size_t)snprintf(o + k, n - k, "%02x", (unsigned char)*s);
    o[k] = 0;
}

/* id của mạng đã lưu có SSID này (-1 nếu không), và id mạng đang dùng */
static int saved_id(const char *ssid, int *current)
{
    static char buf[4096];
    if (current) *current = -1;
    if (wpa(buf, sizeof(buf), "list_networks", NULL, NULL, NULL)) return -1;
    int found = -1;
    char *save = NULL;
    for (char *line = strtok_r(buf, "\n", &save); line; line = strtok_r(NULL, "\n", &save)) {
        if (!strncmp(line, "network id", 10)) continue;
        int id = atoi(line);
        char *t1 = strchr(line, '\t'); if (!t1) continue;
        char *t2 = strchr(t1 + 1, '\t'); if (!t2) continue;
        *t2 = 0;
        char name[WIFI_SSID_MAX]; unescape(t1 + 1, name, sizeof(name));
        if (current && strstr(t2 + 1, "[CURRENT]")) *current = id;
        if (ssid && !strcmp(name, ssid)) found = id;
    }
    return found;
}

void radio_status(wifi_status_t *s)
{
    static char buf[2048];
    memset(s, 0, sizeof(*s));
    if (wpa(buf, sizeof(buf), "status", NULL, NULL, NULL)) return;
    char *save = NULL;
    for (char *line = strtok_r(buf, "\n", &save); line; line = strtok_r(NULL, "\n", &save)) {
        if (!strncmp(line, "wpa_state=", 10)) snprintf(s->state, sizeof(s->state), "%s", line + 10);
        else if (!strncmp(line, "ssid=", 5)) unescape(line + 5, s->ssid, sizeof(s->ssid));
        else if (!strncmp(line, "ip_address=", 11)) snprintf(s->ip, sizeof(s->ip), "%s", line + 11);
    }
    s->connected = !strcmp(s->state, "COMPLETED");
    if (s->connected) {
        char *argv[] = { "iw", "dev", "wlan0", "link", NULL };
        if (wifi_run(argv, buf, sizeof(buf)) == 0) { char *p = strstr(buf, "signal: "); if (p) s->signal = atoi(p + 8); }
    }
}

static int cmp_sig(const void *a, const void *b) { return ((const wifi_net_t *)b)->signal - ((const wifi_net_t *)a)->signal; }

int radio_scan(wifi_net_t *out, wifi_status_t *now)
{
    static char buf[16384];
    wpa(NULL, 0, "scan", NULL, NULL, NULL);
    sleep(3);                                            /* chờ quét xong */
    int n = 0;
    if (wpa(buf, sizeof(buf), "scan_results", NULL, NULL, NULL) == 0) {
        char *save = NULL;
        for (char *line = strtok_r(buf, "\n", &save); line; line = strtok_r(NULL, "\n", &save)) {
            char bssid[24], flags[256], ssid_esc[200] = "";
            int freq, sig;
            /* bssid \t freq \t signal \t flags \t ssid */
            if (sscanf(line, "%23s\t%d\t%d\t%255s", bssid, &freq, &sig, flags) != 4) continue;
            char *t = line; for (int i = 0; i < 4 && t; i++) { t = strchr(t, '\t'); if (t) t++; }
            if (!t || !*t) continue;                        /* mạng ẩn tên: bỏ qua */
            snprintf(ssid_esc, sizeof(ssid_esc), "%s", t);
            char ssid[WIFI_SSID_MAX]; unescape(ssid_esc, ssid, sizeof(ssid));
            int k;
            for (k = 0; k < n; k++) if (!strcmp(out[k].ssid, ssid)) break;   /* cùng tên (mesh): giữ mạnh nhất */
            if (k < n) { if (sig > out[k].signal) { out[k].signal = sig; out[k].freq = freq; } continue; }
            if (n >= WIFI_MAX_NETS) continue;
            memset(&out[n], 0, sizeof(out[n]));
            snprintf(out[n].ssid, sizeof(out[n].ssid), "%s", ssid);
            out[n].signal = sig; out[n].freq = freq;
            out[n].secured = strstr(flags, "WPA") || strstr(flags, "WEP") || strstr(flags, "SAE");
            n++;
        }
    }
    radio_status(now);
    for (int i = 0; i < n; i++) {
        out[i].saved = saved_id(out[i].ssid, NULL) >= 0;
        out[i].current = now->connected && !strcmp(out[i].ssid, now->ssid);
    }
    qsort(out, (size_t)n, sizeof(out[0]), cmp_sig);
    return n;
}

/* xin IP: báo udhcpc đang chạy gia hạn ngay (SIGUSR1), chờ IP; không có thì chạy udhcpc một lần */
static void dhcp_now(void)
{
    char *k[] = { "killall", "-USR1", "udhcpc", NULL };
    wifi_run(k, NULL, 0);
    for (int i = 0; i < 30; i++) {
        wifi_status_t s; radio_status(&s);
        if (s.ip[0]) return;
        usleep(500000);
    }
    char hn[80] = "hostname:";                           /* gửi tên máy (/etc/hostname) để router hiện đúng tên */
    if (gethostname(hn + 9, sizeof(hn) - 9) != 0 || !hn[9]) snprintf(hn + 9, sizeof(hn) - 9, "luckfox");
    char *u[] = { "udhcpc", "-i", "wlan0", "-n", "-q", "-t", "6", "-T", "2", "-x", hn, NULL };
    wifi_run(u, NULL, 0);
}

void radio_connect(const char *ssid, const char *psk)
{
    char out[256], id_s[16], hex[WIFI_SSID_MAX * 2 + 4];
    int cur = -1, id = saved_id(ssid, &cur);
    bool added = false;
    if (psk || id < 0) {                             /* mạng mới / đổi mật khẩu: tạo mục mới */
        if (id >= 0) { snprintf(id_s, sizeof(id_s), "%d", id); wpa(NULL, 0, "remove_network", id_s, NULL, NULL); }
        if (wpa(out, sizeof(out), "add_network", NULL, NULL, NULL)) { wifi_report(WIFI_FAIL, tr("Không tạo được cấu hình mạng")); return; }
        id = atoi(out); added = true;
        snprintf(id_s, sizeof(id_s), "%d", id);
        hex_of(ssid, hex, sizeof(hex));
        wpa(NULL, 0, "set_network", id_s, "ssid", hex);          /* SSID dạng hex: an toàn mọi ký tự */
        wpa(NULL, 0, "set_network", id_s, "scan_ssid", "1");
        if (psk) {
            char q[80]; snprintf(q, sizeof(q), "\"%s\"", psk);
            if (wpa(out, sizeof(out), "set_network", id_s, "psk", q) || strstr(out, "FAIL")) {
                wpa(NULL, 0, "remove_network", id_s, NULL, NULL);
                wifi_report(WIFI_FAIL, tr("Mật khẩu phải dài 8-63 ký tự")); return;
            }
        } else wpa(NULL, 0, "set_network", id_s, "key_mgmt", "NONE");   /* mạng mở */
    } else snprintf(id_s, sizeof(id_s), "%d", id);

    wpa(NULL, 0, "select_network", id_s, NULL, NULL);
    bool handshake = false, ok = false;
    for (int i = 0; i < 40; i++) {                       /* chờ tối đa 20 s */
        usleep(500000);
        wifi_status_t s; radio_status(&s); wifi_set_status(&s);
        if (strstr(s.state, "HANDSHAKE")) handshake = true;
        if (s.connected && !strcmp(s.ssid, ssid)) { ok = true; break; }
    }
    wpa(NULL, 0, "enable_network", "all", NULL, NULL);   /* select_network đã tắt các mạng khác: bật lại */
    if (ok) {
        wpa(NULL, 0, "save_config", NULL, NULL, NULL);
        char *cp[] = { "cp", "/data/wpa_supplicant.conf", "/etc/wpa_supplicant.conf", NULL };
        wifi_run(cp, NULL, 0);
        dhcp_now();
        wifi_status_t s; radio_status(&s);
        wifi_report(WIFI_OK, s.ip[0] ? tr("Đã kết nối %s · IP %s") : tr("Đã kết nối %s, đang chờ IP"), ssid, s.ip);
    } else {
        if (added) wpa(NULL, 0, "remove_network", id_s, NULL, NULL);
        wpa(NULL, 0, "reconnect", NULL, NULL, NULL);     /* quay về mạng đã lưu trước đó */
        if (handshake) wifi_report(WIFI_BAD_PASS, tr("Sai mật khẩu"));
        else wifi_report(WIFI_FAIL, tr("Không kết nối được tới %s"), ssid);
    }
}

void radio_forget(const char *ssid)
{
    int id = saved_id(ssid, NULL);
    if (id < 0) return;
    char id_s[16]; snprintf(id_s, sizeof(id_s), "%d", id);
    wpa(NULL, 0, "remove_network", id_s, NULL, NULL);
    wpa(NULL, 0, "save_config", NULL, NULL, NULL);
    char *cp[] = { "cp", "/data/wpa_supplicant.conf", "/etc/wpa_supplicant.conf", NULL };
    wifi_run(cp, NULL, 0);
    wifi_report(WIFI_IDLE, tr("Đã quên mạng %s"), ssid);
}

bool wifi_forget_all(void)
{
    char out[64] = "";
    char *cp[] = { "cp", "/data/wpa_supplicant.conf", "/etc/wpa_supplicant.conf", NULL };
    if (wpa(out, sizeof(out), "remove_network", "all", NULL, NULL) || !strstr(out, "OK")) return false;
    if (wpa(out, sizeof(out), "save_config", NULL, NULL, NULL) || !strstr(out, "OK")) return false;
    return wifi_run(cp, NULL, 0) == 0;
}

void radio_start(void) { wifi_events_start(); }
#endif
