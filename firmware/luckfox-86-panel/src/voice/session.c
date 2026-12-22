/* Luồng phiên: OTA → WebSocket → hello → listen(auto) → nghe/đọc luân phiên.
 * Bo không có AEC nên micro chỉ gửi khi loa đã phát hết; ngắt lời bằng cách chạm. */
#include "device.h"
#include "http.h"
#include "mic.h"
#include "model.h"
#include "speaker.h"
#include "storage.h"
#include "wake_word.h"
#include "ws.h"
#include <fcntl.h>
#include <poll.h>
#include <pthread.h>
#include <signal.h>
#include <stdatomic.h>
#include <stdio.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

#define NET_TIMEOUT_MS   5000
#define QUIET_LIMIT_S    90       /* không ai nói gì: tự kết thúc, không để micro mở mãi */
#ifndef WAKE_QUIET_S               /* test đặt ngắn lại */
#define WAKE_QUIET_S     15       /* được đánh thức mà chưa nghe ra câu nào: nhiều khả năng là nhầm */
#endif
#define SEND_BURST       4        /* gói mỗi lượt: tiếng giữ lại lúc kết nối phải gửi dần, hàng đợi VAD của server chỉ 32 gói */
#define MIC_RETRY_S      30       /* micro hỏng lúc rảnh: chờ rồi mới thử lại */

typedef struct {
    ws_t ws;
    char id[SESSION_MAX];
    bool discard;                 /* đã ngắt lời: bỏ audio của lượt cũ tới khi có tts:stop */
    bool resume;                  /* lượt đọc đã xong phía server, chờ loa phát hết rồi nghe tiếp */
    time_t last_activity;
    int quiet_limit;
} session_t;

static int wake[2];               /* pipe đánh thức poll: chạm nút, gói micro, loa phát xong */
static atomic_bool tapped, wake_on;

static void wake_up(void) { (void)!write(wake[1], "", 1); }
static void drain_wake(void) { char b[64]; while (read(wake[0], b, sizeof(b)) > 0) {} }
void voice_tap(void) { tapped = true; wake_up(); }
bool voice_wake_enabled(void) { return wake_on; }
void voice_set_wake(bool on) { wake_on = on; store_set_int("wake_word", on); wake_up(); }

static time_t now_s(void)
{
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec;
}

static const char *reject_text(int status)
{
    if (status == 403) return "Server chưa cho phép thiết bị này. Thêm Device ID trong trang quản trị.";
    if (status == 401) return "Server từ chối token của thiết bị.";
    if (status == 503) return "Server chưa sẵn sàng, thử lại sau.";
    return "Server từ chối kết nối.";
}

/* ---------- mở phiên ---------- */
static bool fetch_ota(const char *addr, ota_t *ota)
{
    char url[SERVER_MAX + 40], headers[300], reply[8192];
    url_t u;
    if (server_ota_url(addr, url, sizeof(url)) || url_parse(url, &u)) { model_notice("Địa chỉ server không hợp lệ."); return false; }
    snprintf(headers, sizeof(headers), "Device-Id: %s\r\nClient-Id: %s\r\n", device_id(), device_client_id());
    int st = http_post_json(&u, headers, "{\"application\":{\"version\":\"" FIRMWARE_VERSION "\"},"
                            "\"board\":{\"type\":\"luckfox-86-panel\",\"name\":\"luckfox-86-panel-1408\"}}",
                            reply, sizeof(reply), NET_TIMEOUT_MS);
    if (st < 0) { model_notice("Không kết nối được tới server. Kiểm tra Wi-Fi và địa chỉ server."); return false; }
    if (st != 200) { model_notice(reject_text(st)); return false; }
    if (ota_parse(reply, ota)) { model_notice("Phản hồi của server không hợp lệ."); return false; }
    if (!ota->ws_url[0]) {
        char t[160];
        snprintf(t, sizeof(t), "Mã đăng ký: %s. Nhập mã này trong trang quản trị rồi chạm lại.", ota->code);
        model_notice(t);
        return false;
    }
    return true;
}

static bool wait_hello(session_t *s)
{
    time_t end = now_s() + NET_TIMEOUT_MS / 1000;
    while (now_s() <= end && !tapped) {
        int type = ws_recv(&s->ws, 500);
        if (type == WS_CLOSED) return false;
        if (type != WS_TEXT) continue;
        msg_t m;
        msg_parse((char *)s->ws.buf, &m);
        if (m.type == MSG_HELLO) { strcpy(s->id, m.session_id); return true; }
    }
    return false;
}

static bool open_session(session_t *s)
{
    char addr[SERVER_MAX], headers[900];
    ota_t ota;
    url_t u;
    server_address(addr, sizeof(addr));
    if (!addr[0]) { model_notice("Chưa đặt địa chỉ server. Mở Cài đặt → Server."); return false; }
    if (!fetch_ota(addr, &ota)) return false;
    if (url_parse(ota.ws_url, &u) || strcmp(u.scheme, "ws")) { model_notice("Server trả địa chỉ không hỗ trợ (chỉ dùng được ws://)."); return false; }
    int n = snprintf(headers, sizeof(headers), "Protocol-Version: 1\r\nDevice-Id: %s\r\nClient-Id: %s\r\n", device_id(), device_client_id());
    if (ota.token[0]) snprintf(headers + n, sizeof(headers) - (size_t)n, "Authorization: Bearer %s\r\n", ota.token);
    int st = ws_connect(&s->ws, &u, headers, NET_TIMEOUT_MS);
    if (st) { model_notice(st > 0 ? reject_text(st) : "Không mở được kết nối thoại tới server."); return false; }
    if (ws_send(&s->ws, WS_TEXT, HELLO_JSON, strlen(HELLO_JSON)) || !wait_hello(s)) {
        if (!tapped) model_notice("Server không mở được phiên thoại.");
        return false;
    }
    return true;
}

/* ---------- trong phiên ---------- */
static bool send_text(session_t *s, void (*build)(const char *, char *, size_t))
{
    char b[SESSION_MAX * 6 + 128];
    build(s->id, b, sizeof(b));
    return ws_send(&s->ws, WS_TEXT, b, strlen(b)) == 0;
}

static bool listen_again(session_t *s)
{
    s->resume = false;
    s->last_activity = now_s();
    if (!send_text(s, msg_listen_start)) return false;
    mic_set(MIC_SEND);
    model_state(VOICE_LISTENING);
    return true;
}

static void on_text(session_t *s)
{
    msg_t m;
    msg_parse((char *)s->ws.buf, &m);
    if (m.type != MSG_IGNORED) s->last_activity = now_s();
    switch (m.type) {
    case MSG_STT:
        s->quiet_limit = QUIET_LIMIT_S;
        model_add(true, m.text);
        model_state(VOICE_THINKING);          /* micro vẫn gửi: nếu lượt lỗi, server đã tự nghe lại */
        break;
    case MSG_TTS_START:
        mic_set(MIC_OFF);
        s->discard = s->resume = false;
        model_add(false, "");
        model_state(VOICE_SPEAKING);
        break;
    case MSG_TTS_SENTENCE:
        if (!s->discard) model_append(m.text);
        break;
    case MSG_TTS_STOP:
        speaker_end();
        s->discard = false;
        s->resume = true;
        break;
    default: break;
    }
}

/* Trả false khi người dùng muốn kết thúc phiên */
static bool on_tap(session_t *s)
{
    if (model_current() != VOICE_SPEAKING) return false;
    speaker_abort();
    if (s->resume || s->discard) return true;  /* server đã xong lượt, hoặc đã báo ngắt */
    s->discard = true;
    return send_text(s, msg_abort);
}

/* false = mất kết nối hoặc micro hỏng */
static bool send_mic(session_t *s)
{
    uint8_t pkt[OPUS_PACKET_MAX];
    int n = 0;
    for (int i = 0; i < SEND_BURST && (n = mic_take(pkt)) > 0; i++)
        if (ws_send(&s->ws, WS_BINARY, pkt, (size_t)n)) return false;
    if (n < 0) model_notice("Không thu được âm thanh từ micro.");
    return n >= 0;
}

static void converse(session_t *s)
{
    if (!listen_again(s)) return;
    for (;;) {
        struct pollfd p[2] = { { .fd = s->ws.fd, .events = POLLIN }, { .fd = wake[0], .events = POLLIN } };
        poll(p, 2, 1000);
        drain_wake();
        if (atomic_exchange(&tapped, false) && !on_tap(s)) return;
        if (p[0].revents) {
            int type = ws_recv(&s->ws, 0);
            if (type == WS_CLOSED) {
                /* 1000/1001: server chủ động kết thúc (hết giờ chờ, đăng ký xong, tắt máy chủ) */
                if (s->ws.close_code != 1000 && s->ws.close_code != 1001) model_notice("Mất kết nối tới server.");
                return;
            }
            if (type == WS_TEXT) on_text(s);
            if (type == WS_BINARY && !s->discard && model_current() == VOICE_SPEAKING) speaker_push(s->ws.buf, (int)s->ws.len);
        }
        if (s->resume && speaker_idle() && !listen_again(s)) return;
        if (!send_mic(s)) return;
        if (model_current() != VOICE_SPEAKING && now_s() - s->last_activity > s->quiet_limit) return;
    }
}

/* Chờ lúc rảnh. Trả true nếu được đánh thức bằng giọng nói (micro đang thu tiếp), false nếu do chạm */
static bool wait_start(bool has_wake_word)
{
    bool armed = false;
    time_t retry_at = 0;
    for (;;) {
        bool want = has_wake_word && wake_on;
        if (armed && !want) { mic_set(MIC_OFF); armed = false; }
        if (!armed && want && speaker_idle() && now_s() >= retry_at) { mic_set(MIC_WAKE); armed = true; }
        struct pollfd p = { .fd = wake[0], .events = POLLIN };
        poll(&p, 1, want && !armed ? 1000 : -1);
        drain_wake();
        if (atomic_exchange(&tapped, false)) { mic_set(MIC_OFF); return false; }
        if (!armed) continue;
        if (mic_woken()) return true;
        uint8_t pkt[OPUS_PACKET_MAX];
        if (mic_take(pkt) < 0) { armed = false; retry_at = now_s() + MIC_RETRY_S; }
    }
}

static void *session_thread(void *arg)
{
    (void)arg;
    bool has_wake_word = wake_word_init();
    for (;;) {
        bool woken = wait_start(has_wake_word);
        static session_t s;
        memset(&s, 0, sizeof(s));
        s.quiet_limit = woken ? WAKE_QUIET_S : QUIET_LIMIT_S;
        s.ws.fd = -1;
        model_notice("");
        model_state(VOICE_CONNECTING);
        if (open_session(&s)) converse(&s);
        tapped = false;                        /* chạm trong lúc đang nối = hủy */
        mic_set(MIC_OFF);
        speaker_abort();
        ws_close(&s.ws);
        model_state(VOICE_IDLE);
    }
    return NULL;
}

void voice_start(void)
{
    signal(SIGPIPE, SIG_IGN);
    if (pipe(wake)) return;
    for (int i = 0; i < 2; i++) {
        fcntl(wake[i], F_SETFL, O_NONBLOCK);
        fcntl(wake[i], F_SETFD, FD_CLOEXEC);
    }
    wake_on = store_get_int("wake_word", 1) != 0;
    mic_start(wake_up);
    speaker_start(wake_up);
    pthread_t t;
    if (pthread_create(&t, NULL, session_thread, NULL) == 0) pthread_detach(t);
}
