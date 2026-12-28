/* Quản lý Wi-Fi qua wpa_cli (wpa_supplicant đọc /data/wpa_supplicant.conf, update_config=1).
 * Mọi lệnh chạy trong một luồng nền (quét mất vài giây); UI gửi yêu cầu và đọc kết quả qua wifi_get.
 * wpa_cli được gọi bằng fork/exec với argv riêng (không qua shell) -> SSID/mật khẩu có ký tự lạ vẫn an toàn.
 * Trên Mac: dữ liệu giả để dựng giao diện. */
#include "wifi.h"
#include "lang.h"
#include <pthread.h>
#include <signal.h>
#include <stdarg.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/wait.h>
#include <time.h>
#include <fcntl.h>
#include <unistd.h>

static pthread_mutex_t mu = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t cv = PTHREAD_COND_INITIALIZER;
static wifi_net_t nets[WIFI_MAX_NETS];
static int n_nets;
static wifi_status_t st;
static wifi_op_t op = WIFI_IDLE;
static char msg[128];
static atomic_uint ver;

/* yêu cầu từ UI, làm lần lượt */
enum { REQ_NONE, REQ_SCAN, REQ_CONNECT, REQ_FORGET };
#define REQS 4
typedef struct { int kind; char ssid[WIFI_SSID_MAX], psk[72]; bool has_psk; } req_t;
static req_t queue[REQS];
static int queued;

static void bump(void) { ver++; }

static void set_op(wifi_op_t o)
{
    pthread_mutex_lock(&mu);
    op = o;
    pthread_mutex_unlock(&mu);
    bump();
}

static void report(wifi_op_t o, const char *fmt, ...)
{
    va_list a;
    va_start(a, fmt);
    pthread_mutex_lock(&mu);
    vsnprintf(msg, sizeof(msg), fmt, a);
    op = o;
    pthread_mutex_unlock(&mu);
    va_end(a);
    bump();
}

static void set_status(const wifi_status_t *s)
{
    pthread_mutex_lock(&mu);
    bool changed = strcmp(s->state, st.state) || strcmp(s->ssid, st.ssid) || strcmp(s->ip, st.ip) || abs(s->signal - st.signal) > 3;
    st = *s;
    pthread_mutex_unlock(&mu);
    if (changed) bump();
}

/* ---------- chạy lệnh ---------- */
#ifdef APP_BOARD
/* chạy argv, gom stdout vào out (đã kết thúc \0). Trả mã thoát (-1 nếu lỗi). */
static int run(char *const argv[], char *out, size_t cap)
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
    return run(argv, out, cap);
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

static void read_status(wifi_status_t *s)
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
        if (run(argv, buf, sizeof(buf)) == 0) { char *p = strstr(buf, "signal: "); if (p) s->signal = atoi(p + 8); }
    }
}

static int cmp_sig(const void *a, const void *b) { return ((const wifi_net_t *)b)->signal - ((const wifi_net_t *)a)->signal; }

static void do_scan(void)
{
    static char buf[16384];
    wpa(NULL, 0, "scan", NULL, NULL, NULL);
    sleep(3);                                            /* chờ quét xong */
    wifi_net_t tmp[WIFI_MAX_NETS]; int n = 0;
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
            for (k = 0; k < n; k++) if (!strcmp(tmp[k].ssid, ssid)) break;   /* cùng tên (mesh): giữ mạnh nhất */
            if (k < n) { if (sig > tmp[k].signal) { tmp[k].signal = sig; tmp[k].freq = freq; } continue; }
            if (n >= WIFI_MAX_NETS) continue;
            memset(&tmp[n], 0, sizeof(tmp[n]));
            snprintf(tmp[n].ssid, sizeof(tmp[n].ssid), "%s", ssid);
            tmp[n].signal = sig; tmp[n].freq = freq;
            tmp[n].secured = strstr(flags, "WPA") || strstr(flags, "WEP") || strstr(flags, "SAE");
            n++;
        }
    }
    wifi_status_t s; read_status(&s);
    for (int i = 0; i < n; i++) {
        tmp[i].saved = saved_id(tmp[i].ssid, NULL) >= 0;
        tmp[i].current = s.connected && !strcmp(tmp[i].ssid, s.ssid);
    }
    qsort(tmp, (size_t)n, sizeof(tmp[0]), cmp_sig);
    pthread_mutex_lock(&mu);
    memcpy(nets, tmp, sizeof(tmp[0]) * (size_t)n); n_nets = n; st = s;
    pthread_mutex_unlock(&mu);
}

/* ---------- nhật ký sự kiện wpa_supplicant (theo dõi rớt mạng) ----------
 * Luồng riêng gắn vào ctrl socket /var/run/wpa_supplicant/wlan0 (ATTACH) và ghi mọi sự kiện đáng chú ý kèm
 * giờ vào /tmp/wifi_events.log: CONNECTED, DISCONNECTED (có reason=, locally_generated=), ASSOC-REJECT,
 * SSID-TEMP-DISABLED, NETWORK-NOT-FOUND, "Trying to associate"... Bỏ các dòng quét (SCAN-*, BSS-*).
 * File > 256 KB thì đổi tên thành .1. wpa_supplicant khởi động lại thì tự gắn lại. */
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/un.h>
#include <poll.h>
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
        rc = run(argv, out, sizeof(out));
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

/* xin IP: báo udhcpc đang chạy gia hạn ngay (SIGUSR1), chờ IP; không có thì chạy udhcpc một lần */
static void dhcp_now(void)
{
    char *k[] = { "killall", "-USR1", "udhcpc", NULL };
    run(k, NULL, 0);
    for (int i = 0; i < 30; i++) {
        wifi_status_t s; read_status(&s);
        if (s.ip[0]) return;
        usleep(500000);
    }
    char hn[80] = "hostname:";                           /* gửi tên máy (/etc/hostname) để router hiện đúng tên */
    if (gethostname(hn + 9, sizeof(hn) - 9) != 0 || !hn[9]) snprintf(hn + 9, sizeof(hn) - 9, "luckfox");
    char *u[] = { "udhcpc", "-i", "wlan0", "-n", "-q", "-t", "6", "-T", "2", "-x", hn, NULL };
    run(u, NULL, 0);
}

static void do_connect(const char *ssid, const char *psk, bool has_psk)
{
    char out[256], id_s[16], hex[WIFI_SSID_MAX * 2 + 4];
    int cur = -1, id = saved_id(ssid, &cur);
    bool added = false;
    if (has_psk || id < 0) {                             /* mạng mới / đổi mật khẩu: tạo mục mới */
        if (id >= 0) { snprintf(id_s, sizeof(id_s), "%d", id); wpa(NULL, 0, "remove_network", id_s, NULL, NULL); }
        if (wpa(out, sizeof(out), "add_network", NULL, NULL, NULL)) { report(WIFI_FAIL, tr("Không tạo được cấu hình mạng")); return; }
        id = atoi(out); added = true;
        snprintf(id_s, sizeof(id_s), "%d", id);
        hex_of(ssid, hex, sizeof(hex));
        wpa(NULL, 0, "set_network", id_s, "ssid", hex);          /* SSID dạng hex: an toàn mọi ký tự */
        wpa(NULL, 0, "set_network", id_s, "scan_ssid", "1");
        if (has_psk) {
            char q[80]; snprintf(q, sizeof(q), "\"%s\"", psk);
            if (wpa(out, sizeof(out), "set_network", id_s, "psk", q) || strstr(out, "FAIL")) {
                wpa(NULL, 0, "remove_network", id_s, NULL, NULL);
                report(WIFI_FAIL, tr("Mật khẩu phải dài 8-63 ký tự")); return;
            }
        } else wpa(NULL, 0, "set_network", id_s, "key_mgmt", "NONE");   /* mạng mở */
    } else snprintf(id_s, sizeof(id_s), "%d", id);

    wpa(NULL, 0, "select_network", id_s, NULL, NULL);
    bool handshake = false, ok = false;
    for (int i = 0; i < 40; i++) {                       /* chờ tối đa 20 s */
        usleep(500000);
        wifi_status_t s; read_status(&s); set_status(&s);
        if (strstr(s.state, "HANDSHAKE")) handshake = true;
        if (s.connected && !strcmp(s.ssid, ssid)) { ok = true; break; }
    }
    wpa(NULL, 0, "enable_network", "all", NULL, NULL);   /* select_network đã tắt các mạng khác: bật lại */
    if (ok) {
        wpa(NULL, 0, "save_config", NULL, NULL, NULL);
        char *cp[] = { "cp", "/data/wpa_supplicant.conf", "/etc/wpa_supplicant.conf", NULL };
        run(cp, NULL, 0);
        dhcp_now();
        wifi_status_t s; read_status(&s);
        report(WIFI_OK, s.ip[0] ? tr("Đã kết nối %s · IP %s") : tr("Đã kết nối %s, đang chờ IP"), ssid, s.ip);
    } else {
        if (added) wpa(NULL, 0, "remove_network", id_s, NULL, NULL);
        wpa(NULL, 0, "reconnect", NULL, NULL, NULL);     /* quay về mạng đã lưu trước đó */
        if (handshake) report(WIFI_BAD_PASS, tr("Sai mật khẩu"));
        else report(WIFI_FAIL, tr("Không kết nối được tới %s"), ssid);
    }
}

static void do_forget(const char *ssid)
{
    int id = saved_id(ssid, NULL);
    if (id < 0) return;
    char id_s[16]; snprintf(id_s, sizeof(id_s), "%d", id);
    wpa(NULL, 0, "remove_network", id_s, NULL, NULL);
    wpa(NULL, 0, "save_config", NULL, NULL, NULL);
    char *cp[] = { "cp", "/data/wpa_supplicant.conf", "/etc/wpa_supplicant.conf", NULL };
    run(cp, NULL, 0);
    report(WIFI_IDLE, tr("Đã quên mạng %s"), ssid);
}

bool wifi_forget_all(void)
{
    char out[64] = "";
    char *cp[] = { "cp", "/data/wpa_supplicant.conf", "/etc/wpa_supplicant.conf", NULL };
    if (wpa(out, sizeof(out), "remove_network", "all", NULL, NULL) || !strstr(out, "OK")) return false;
    if (wpa(out, sizeof(out), "save_config", NULL, NULL, NULL) || !strstr(out, "OK")) return false;
    return run(cp, NULL, 0) == 0;
}
#else
/* ---------- Mac: dữ liệu giả ---------- */
static char mock_cur[WIFI_SSID_MAX] = "MyWiFi";
bool wifi_forget_all(void) { return true; }
static char mock_saved[4][WIFI_SSID_MAX] = { "MyWiFi" };
static void read_status(wifi_status_t *s)
{
    memset(s, 0, sizeof(*s));
    if (mock_cur[0]) { strcpy(s->state, "COMPLETED"); snprintf(s->ssid, sizeof(s->ssid), "%s", mock_cur); strcpy(s->ip, "192.168.1.88"); s->signal = -55; s->connected = true; }
    else strcpy(s->state, "SCANNING");
}
static bool mock_is_saved(const char *n) { for (int i = 0; i < 4; i++) if (!strcmp(mock_saved[i], n)) return true; return false; }
static void do_scan(void)
{
    static const struct { const char *s; int sig; bool sec; } M[] = {
        {"MyWiFi", -55, true}, {"Hang_Xom", -58, true}, {"Quán Cà Phê Free", -66, false},
        {"Tang2_WiFi", -71, true}, {"Nhà_Bên_Cạnh", -79, true}, {"TP-LINK_A3F2", -84, true} };
    sleep(2);
    pthread_mutex_lock(&mu);
    n_nets = 0;
    for (unsigned i = 0; i < sizeof(M) / sizeof(M[0]); i++) {
        wifi_net_t *x = &nets[n_nets++];
        memset(x, 0, sizeof(*x));
        snprintf(x->ssid, sizeof(x->ssid), "%s", M[i].s);
        x->signal = M[i].sig; x->secured = M[i].sec; x->saved = mock_is_saved(M[i].s);
        x->current = !strcmp(M[i].s, mock_cur);
    }
    read_status(&st);
    pthread_mutex_unlock(&mu);
}
static void do_connect(const char *ssid, const char *psk, bool has_psk)
{
    sleep(2);
    if (has_psk && strcmp(psk, "12345678")) { report(WIFI_BAD_PASS, tr("Sai mật khẩu")); return; }
    snprintf(mock_cur, sizeof(mock_cur), "%s", ssid);
    for (int i = 0; i < 4; i++) if (!mock_saved[i][0] || !strcmp(mock_saved[i], ssid)) { snprintf(mock_saved[i], WIFI_SSID_MAX, "%s", ssid); break; }
    report(WIFI_OK, tr("Đã kết nối %s · IP 192.168.1.88"), ssid);
}
static void do_forget(const char *ssid)
{
    for (int i = 0; i < 4; i++) if (!strcmp(mock_saved[i], ssid)) mock_saved[i][0] = 0;
    if (!strcmp(mock_cur, ssid)) mock_cur[0] = 0;
    report(WIFI_IDLE, tr("Đã quên mạng %s"), ssid);
}
#endif

/* Lấy yêu cầu kế tiếp, chờ tối đa 3 giây. kind = REQ_NONE: chưa có gì */
static req_t next_req(void)
{
    req_t r = { 0 };
    struct timespec ts;
    clock_gettime(CLOCK_REALTIME, &ts);
    ts.tv_sec += 3;
    pthread_mutex_lock(&mu);
    if (!queued) pthread_cond_timedwait(&cv, &mu, &ts);
    if (queued) {
        r = queue[0];
        memmove(queue, queue + 1, sizeof(queue[0]) * (size_t)--queued);
        memset(&queue[queued], 0, sizeof(queue[0]));      /* không để mật khẩu nằm lại */
    }
    pthread_mutex_unlock(&mu);
    return r;
}

static void *worker(void *arg)
{
    (void)arg;
    for (;;) {
        wifi_status_t s;
        read_status(&s);
        set_status(&s);
        req_t r = next_req();
        if (r.kind == REQ_SCAN) { set_op(WIFI_SCANNING); do_scan(); set_op(WIFI_IDLE); }
        else if (r.kind == REQ_CONNECT) {
            report(WIFI_CONNECTING, tr("Đang kết nối %s…"), r.ssid);
            do_connect(r.ssid, r.psk, r.has_psk);
            memset(r.psk, 0, sizeof(r.psk));
            do_scan(); bump();                            /* cập nhật danh sách + trạng thái */
        } else if (r.kind == REQ_FORGET) { do_forget(r.ssid); do_scan(); bump(); }
    }
    return NULL;
}

static void post(int kind, const char *ssid, const char *psk)
{
    pthread_mutex_lock(&mu);
    if (kind != REQ_SCAN || !queued) {                    /* việc nào xong cũng quét lại: đang có việc chờ thì khỏi xếp thêm lần quét */
        if (queued == REQS) queued--;                     /* đầy: việc mới bấm thay việc cuối */
        req_t *r = &queue[queued++];
        *r = (req_t){ .kind = kind, .has_psk = psk != NULL };
        snprintf(r->ssid, sizeof(r->ssid), "%s", ssid ? ssid : "");
        snprintf(r->psk, sizeof(r->psk), "%s", psk ? psk : "");
        pthread_cond_signal(&cv);
    }
    pthread_mutex_unlock(&mu);
}

void wifi_start(void)
{
    static bool started;
    if (started) return;
    started = true;
    signal(SIGCHLD, SIG_DFL);
    pthread_t t;
    if (pthread_create(&t, NULL, worker, NULL) == 0) pthread_detach(t);
#ifdef APP_BOARD
    pthread_t e;
    if (pthread_create(&e, NULL, ev_thread, NULL) == 0) pthread_detach(e);
#endif
}

void wifi_scan(void) { post(REQ_SCAN, NULL, NULL); }
void wifi_connect(const char *ssid, const char *psk) { post(REQ_CONNECT, ssid, psk); }
void wifi_forget(const char *ssid) { post(REQ_FORGET, ssid, NULL); }
uint32_t wifi_version(void) { return ver; }

int wifi_get(wifi_net_t *out, int max, wifi_status_t *s, wifi_op_t *o, char *m, int mlen)
{
    pthread_mutex_lock(&mu);
    int n = n_nets < max ? n_nets : max;
    if (out) memcpy(out, nets, sizeof(nets[0]) * (size_t)n);
    if (s) *s = st;
    if (o) *o = op;
    if (m) snprintf(m, (size_t)mlen, "%s", msg);
    pthread_mutex_unlock(&mu);
    return n;
}

bool wifi_link(char *ssid, size_t cap, int *dbm)
{
    pthread_mutex_lock(&mu);
    bool on = st.connected;
    if (ssid) snprintf(ssid, cap, "%s", on ? st.ssid : "");
    if (dbm) *dbm = on ? st.signal : 0;
    pthread_mutex_unlock(&mu);
    return on;
}

void wifi_clear_result(void)
{
    pthread_mutex_lock(&mu);
    if (op == WIFI_OK || op == WIFI_FAIL || op == WIFI_BAD_PASS) { op = WIFI_IDLE; bump(); }
    pthread_mutex_unlock(&mu);
}
