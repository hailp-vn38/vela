/* Wi-Fi: hàng đợi yêu cầu, luồng nền và bản chụp trạng thái cho giao diện. Mọi việc chạm vào sóng (quét mất vài giây) chạy
 * trong luồng nền qua wifi_radio.h; UI gửi yêu cầu và đọc kết quả qua wifi_get. */
#include "wifi_radio.h"
#include "lang.h"
#include <pthread.h>
#include <signal.h>
#include <stdarg.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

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

void wifi_report(wifi_op_t o, const char *fmt, ...)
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

void wifi_set_status(const wifi_status_t *s)
{
    pthread_mutex_lock(&mu);
    bool changed = strcmp(s->state, st.state) || strcmp(s->ssid, st.ssid) || strcmp(s->ip, st.ip) || abs(s->signal - st.signal) > 3;
    st = *s;
    pthread_mutex_unlock(&mu);
    if (changed) bump();
}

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

static void scan(void)
{
    static wifi_net_t found[WIFI_MAX_NETS];
    wifi_status_t s;
    int n = radio_scan(found, &s);
    pthread_mutex_lock(&mu);
    memcpy(nets, found, sizeof(nets[0]) * (size_t)n);
    n_nets = n;
    st = s;
    pthread_mutex_unlock(&mu);
}

static void *worker(void *arg)
{
    (void)arg;
    for (;;) {
        wifi_status_t s;
        radio_status(&s);
        wifi_set_status(&s);
        req_t r = next_req();
        if (r.kind == REQ_SCAN) { set_op(WIFI_SCANNING); scan(); set_op(WIFI_IDLE); }
        else if (r.kind == REQ_CONNECT) {
            wifi_report(WIFI_CONNECTING, tr("Đang kết nối %s…"), r.ssid);
            radio_connect(r.ssid, r.has_psk ? r.psk : NULL);
            memset(r.psk, 0, sizeof(r.psk));
            scan(); bump();                            /* cập nhật danh sách + trạng thái */
        } else if (r.kind == REQ_FORGET) { radio_forget(r.ssid); scan(); bump(); }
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
    radio_start();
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
