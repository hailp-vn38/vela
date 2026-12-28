/* Luồng phiên: OTA → WebSocket → hello → listen(auto) → nghe/đọc luân phiên.
 * Bo không có AEC nên micro chỉ gửi khi loa đã phát hết; ngắt lời bằng cách chạm. */
#include "chime.h"
#include "device.h"
#include "driver.h"
#include "http.h"
#include "lang.h"
#include "log.h"
#include "mcp.h"
#include "mic.h"
#include "model.h"
#include "mono.h"
#include "player.h"
#include "speaker.h"
#include "storage.h"
#include "update.h"
#include "utf8.h"
#include "wake_word.h"
#include "ws.h"
#include <fcntl.h>
#include <poll.h>
#include <pthread.h>
#include <signal.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

#define NET_TIMEOUT_MS   5000
#define QUIET_LIMIT_S    60       /* không ai nói gì: tự kết thúc, không để micro mở mãi */
#ifndef WAKE_QUIET_S               /* test đặt ngắn lại */
#define WAKE_QUIET_S     15       /* được đánh thức mà chưa nghe ra câu nào: nhiều khả năng là nhầm */
#endif
#define CODE_WAIT_S      3        /* mở được phiên rồi, chờ xem server có gửi mã đăng ký không */
#define CHECK_EVERY_S    3        /* chờ nhập mã: hỏi lại server */
#define SEND_BURST       4        /* gói mỗi lượt: tiếng giữ lại lúc kết nối phải gửi dần, hàng đợi VAD của server chỉ 32 gói */
#define READ_GAP_MS      1100     /* server chỉ nhận một lời đọc mỗi giây */
#define MIC_RETRY_S      30       /* micro hỏng lúc rảnh: chờ rồi mới thử lại */

typedef struct {
    ws_t ws;
    char id[SESSION_MAX];
    bool discard;                 /* đã ngắt lời: bỏ audio của lượt cũ tới khi có tts:stop */
    bool resume;                  /* lượt đọc đã xong phía server, chờ loa phát hết rồi nghe tiếp */
    bool replying;                /* lượt này đã có dòng lời đáp */
    bool skip;                    /* xin bỏ đoạn đang chờ đọc: ngắt ngay khi server bắt đầu đọc */
    int say;                      /* đang đọc đoạn nào trong asked */
    int64_t said_at;              /* lúc nhờ đọc đoạn đó */
    time_t last_activity;
    int quiet_limit;
} session_t;

static int wake[2];               /* pipe đánh thức poll: chạm nút, gói micro, loa phát xong */
static atomic_bool tapped, wake_on, checking, read_stop;
static pthread_mutex_t speak_mu = PTHREAD_MUTEX_INITIALIZER;
/* Lời nhờ đọc. read: đọc hết thì đóng phiên */
typedef struct { int n; bool read; char text[READ_MAX][SPEAK_MAX]; } speech_t;
static speech_t waiting, asked;   /* asked: của phiên đang chạy, chỉ luồng phiên dùng */

static void wake_up(void) { (void)!write(wake[1], "", 1); }
static void drain_wake(void) { char b[64]; while (read(wake[0], b, sizeof(b)) > 0) {} }
static int get_level(void) { return model_current() == VOICE_SPEAKING ? speaker_level() : mic_level(); }

static void tap(void) { tapped = true; wake_up(); }

static bool busy(void) { return waiting.n || model_current() != VOICE_IDLE || voice_reading() >= 0; }      /* gọi khi giữ speak_mu */

static bool speak(const char *text)
{
    pthread_mutex_lock(&speak_mu);
    bool ok = !busy();
    if (ok) {
        waiting.n = 1;
        waiting.read = false;
        waiting.text[0][0] = 0;
        utf8_append(waiting.text[0], SPEAK_MAX, text);
        tap();
    }
    pthread_mutex_unlock(&speak_mu);
    return ok;
}

static bool read_aloud(char (*text)[SPEAK_MAX], int n)
{
    if (n < 1 || n > READ_MAX) return false;
    pthread_mutex_lock(&speak_mu);
    bool ok = !busy();
    if (ok) {
        waiting.n = n;
        waiting.read = true;
        memcpy(waiting.text, text, (size_t)n * SPEAK_MAX);
        read_stop = false;
        model_read(0);
        tap();
    }
    pthread_mutex_unlock(&speak_mu);
    return ok;
}

static void read_skip(void) { if (voice_reading() >= 0) tap(); }
static void stop_reading(void) { if (voice_reading() >= 0) { read_stop = true; tap(); } }

/* Mở phiên: lấy lời đang chờ và hết rảnh trong cùng một lần khóa, nên lời gửi tới hoặc vào kịp phiên này, hoặc bị từ chối */
static void begin(void)
{
    pthread_mutex_lock(&speak_mu);
    asked = waiting;
    waiting.n = 0;
    waiting.read = false;
    if (asked.n) tapped = false;                          /* lần chạm của chính lời này, đừng để nó hủy phiên */
    model_state(VOICE_CONNECTING);
    pthread_mutex_unlock(&speak_mu);
}

bool voice_wake_enabled(void) { return wake_on; }
static bool tap_only(void) { return !wake_on || player_busy(); }
const voice_driver_t session_driver = { .tap = tap, .speak = speak, .read = read_aloud, .read_skip = read_skip, .read_stop = stop_reading, .level = get_level, .tap_only = tap_only };

void voice_check(bool on) { model_link(on ? LINK_CHECKING : LINK_NONE, ""); checking = on; wake_up(); }
void voice_set_wake(bool on) { wake_on = on; store_set_int("wake_word", on); wake_up(); }

void voice_set_tools(char *list) { mcp_set_tools(list); }
bool voice_tool_next(voice_tool_t *call) { return mcp_next(call); }
void voice_tool_done(const voice_tool_t *call, const char *text, bool error) { mcp_done(call, text, error); wake_up(); }

static time_t now_s(void) { return (time_t)mono_s(); }

/* Loại của lỗi vừa trả về khi mở phiên; chỉ luồng phiên dùng */
static voice_fault_t fault;
static const char *fail(voice_fault_t f, const char *text) { fault = f; return text; }

static const char *reject_text(int status)
{
    if (status == 403) return fail(FAULT_DENIED, tr("Server chưa cho phép thiết bị này. Thêm Device ID trong trang quản trị."));
    if (status == 401) return fail(FAULT_REFUSED, tr("Server từ chối token của thiết bị."));
    if (status == 503) return fail(FAULT_REFUSED, tr("Server chưa sẵn sàng, thử lại sau."));
    return fail(FAULT_REFUSED, tr("Server từ chối kết nối."));
}

/* ---------- mở phiên ---------- */
/* Trả câu báo lỗi, NULL nếu ota dùng được */
static const char *fetch_ota(ota_t *ota)
{
    char addr[SERVER_MAX], url[SERVER_MAX + 40], headers[300], body[512], reply[8192];
    url_t u;
    server_address(addr, sizeof(addr));
    if (!addr[0]) return fail(FAULT_ADDRESS, tr("Chưa đặt địa chỉ server. Mở Cài đặt → Trợ lý."));
    if (server_ota_url(addr, url, sizeof(url)) || url_parse(url, &u)) return fail(FAULT_ADDRESS, tr("Địa chỉ server không hợp lệ."));
    snprintf(headers, sizeof(headers), "Device-Id: %s\r\nClient-Id: %s\r\n", device_id(), device_client_id());
    update_request(body, sizeof(body));
    int st = http_post_json(&u, headers, body, reply, sizeof(reply), NET_TIMEOUT_MS);
    if (st != 200) log_line("thoại: hỏi server hỏng, mã %d", st);
    if (st < 0) return fail(FAULT_NO_SERVER, tr("Không kết nối được tới server. Kiểm tra Wi-Fi và địa chỉ server."));
    if (st != 200) return reject_text(st);
    return ota_parse(reply, ota) ? fail(FAULT_REFUSED, tr("Phản hồi của server không hợp lệ.")) : NULL;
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
        if (m.type == MSG_HELLO) { strcpy(s->id, m.session_id); mcp_open(s->id); return true; }
    }
    return false;
}

/* Trả câu báo lỗi, NULL nếu đã mở được phiên hoặc server đưa mã đăng ký (code khác rỗng) */
static const char *open_session(session_t *s, char *code, size_t cap)
{
    char headers[900];
    ota_t ota;
    url_t u;
    const char *err = fetch_ota(&ota);
    if (err) return err;
    if (!ota.ws_url[0]) { snprintf(code, cap, "%s", ota.code); return NULL; }
    if (url_parse(ota.ws_url, &u) || strcmp(u.scheme, "ws")) return fail(FAULT_REFUSED, tr("Server trả địa chỉ không hỗ trợ (chỉ dùng được ws://)."));
    int n = snprintf(headers, sizeof(headers), "Protocol-Version: 1\r\nDevice-Id: %s\r\nClient-Id: %s\r\n", device_id(), device_client_id());
    if (ota.token[0]) snprintf(headers + n, sizeof(headers) - (size_t)n, "Authorization: Bearer %s\r\n", ota.token);
    int st = ws_connect(&s->ws, &u, headers, NET_TIMEOUT_MS);
    if (st) log_line("thoại: mở WebSocket hỏng, mã %d", st);
    if (st) return st > 0 ? reject_text(st) : fail(FAULT_REFUSED, tr("Không mở được kết nối thoại tới server."));
    if (ws_send(&s->ws, WS_TEXT, HELLO_JSON, strlen(HELLO_JSON)) || !wait_hello(s)) return fail(FAULT_REFUSED, tr("Server không mở được phiên thoại."));
    return NULL;
}

/* ---------- kiểm tra server, chờ nhập mã đăng ký ---------- */

/* Thiết bị chưa đăng ký vẫn mở được phiên, rồi server gửi mã trong đó. Thiết bị đã đăng ký thì không có dòng nào tới.
 * false = server đóng kết nối */
static bool wait_code(session_t *s, char *code, size_t cap)
{
    time_t end = now_s() + CODE_WAIT_S;
    while (now_s() < end && checking) {
        int type = ws_recv(&s->ws, 200);
        msg_t m;
        if (type == WS_CLOSED) return false;
        if (type != WS_TEXT) continue;
        msg_parse((char *)s->ws.buf, &m);
        if (m.type == MSG_STT && enroll_code(m.text, code, cap)) return true;
    }
    return true;
}

static void check_server(void)
{
    static session_t s;
    char code[32] = "";
    memset(&s, 0, sizeof(s));
    s.ws.fd = -1;
    bool had_code = voice_link(NULL, 0) == LINK_CODE;
    if (!had_code) model_link(LINK_CHECKING, "");
    const char *err = open_session(&s, code, sizeof(code));
    if (!err && !code[0] && !wait_code(&s, code, sizeof(code))) err = fail(FAULT_REFUSED, tr("Server vừa mở phiên đã đóng lại."));
    if (checking && code[0]) {
        model_link(LINK_CODE, code);
        while (checking && s.ws.fd >= 0 && ws_recv(&s.ws, 500) != WS_CLOSED) {}   /* server đóng khi mã được nhập hoặc hết hạn */
    } else if (checking && !(err && had_code)) {                /* đang chờ nhập mã mà rớt mạng: giữ mã, lát nữa hỏi lại */
        model_link(!err ? LINK_OK : fault == FAULT_NO_SERVER ? LINK_UNREACHABLE : LINK_FAIL, err ? err : "");
        checking = false;
    }
    ws_close(&s.ws);
    if (!checking && voice_link(NULL, 0) == LINK_CODE) model_link(LINK_NONE, "");
}

/* ---------- trong phiên ---------- */
static bool send_text(session_t *s, void (*build)(const char *, char *, size_t))
{
    char b[SESSION_MAX * 6 + 128];
    build(s->id, b, sizeof(b));
    return ws_send(&s->ws, WS_TEXT, b, strlen(b)) == 0;
}

/* Gửi rồi free; NULL = không có gì để gửi */
static bool send_reply(session_t *s, char *text)
{
    bool ok = !text || ws_send(&s->ws, WS_TEXT, text, strlen(text)) == 0;
    free(text);
    return ok;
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

/* Lời của LLM tới bằng llm, đoạn đầu trước cả tts:start; lời đọc thẳng tới bằng tts:sentence_start */
static void open_reply(session_t *s)
{
    if (!s->replying) model_add(false, "");
    s->replying = true;
}

static bool on_tap(session_t *s);

/* false = mất kết nối */
static bool on_text(session_t *s)
{
    msg_t m;
    char code[32];
    msg_parse((char *)s->ws.buf, &m);
    if (m.type != MSG_IGNORED) s->last_activity = now_s();
    switch (m.type) {
    case MSG_STT:
        if (enroll_code(m.text, code, sizeof(code))) { model_link(LINK_CODE, code); checking = true; break; }
        s->quiet_limit = QUIET_LIMIT_S;
        s->replying = false;
        model_add(true, m.text);
        model_state(VOICE_THINKING);          /* micro vẫn gửi: nếu lượt lỗi, server đã tự nghe lại */
        break;
    case MSG_TTS_START:
        mic_set(MIC_OFF);
        s->discard = s->resume = false;
        open_reply(s);
        model_state(VOICE_SPEAKING);
        if (s->skip) { s->skip = false; return on_tap(s); }
        break;
    case MSG_LLM:
    case MSG_TTS_SENTENCE:
        if (s->discard) break;
        open_reply(s);
        model_append(m.text);
        break;
    case MSG_TTS_STOP:
        speaker_end();
        s->discard = s->replying = false;
        s->resume = true;
        break;
    case MSG_SPEECH_REJECTED:
        log_line("thoại: server không đọc: %.200s", (char *)s->ws.buf);
        if (asked.read) model_fault(FAULT_REFUSED, tr("Server không đọc được tin."));
        return false;
    case MSG_MCP: return send_reply(s, mcp_handle((char *)s->ws.buf));
    default: break;
    }
    return true;
}

/* Trả false khi người dùng muốn kết thúc phiên */
static bool on_tap(session_t *s)
{
    if (model_current() != VOICE_SPEAKING) { s->skip = asked.read; return asked.read; }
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
    if (n < 0) model_fault(FAULT_MIC, tr("Không thu được âm thanh từ micro."));
    return n >= 0;
}

static bool ask_speech(session_t *s)
{
    char b[SPEAK_MAX * 2 + SESSION_MAX * 6 + 128];
    msg_direct_speech(s->id, asked.text[s->say], b, sizeof(b));
    s->last_activity = now_s();
    s->said_at = mono_ms();
    s->resume = s->replying = false;
    if (asked.read) model_read(s->say);
    model_state(VOICE_THINKING);
    return ws_send(&s->ws, WS_TEXT, b, strlen(b)) == 0;
}

/* Loa phát xong một lượt. false = hết việc hoặc mất kết nối */
static bool next_turn(session_t *s)
{
    if (player_requested()) return false;      /* vừa nhờ mở nhạc: xong phiên thì nhạc mới có loa để phát */
    if (!asked.read) return listen_again(s);
    if (s->say + 1 >= asked.n) return false;
    if (mono_ms() - s->said_at < READ_GAP_MS) return true;
    s->say++;
    return ask_speech(s);
}

/* Có lời trong asked thì nhờ server đọc trước, không thì nghe ngay */
static void converse(session_t *s)
{
    if (asked.read && read_stop) return;
    if (!(asked.n ? ask_speech(s) : listen_again(s))) return;
    if (!asked.n && !mic_spoken()) chime_play();          /* đang nói liền sau từ đánh thức thì đừng kêu đè lên */
    for (;;) {
        struct pollfd p[2] = { { .fd = s->ws.fd, .events = POLLIN }, { .fd = wake[0], .events = POLLIN } };
        poll(p, 2, s->resume && asked.read ? 50 : 1000);
        drain_wake();
        if (asked.read && read_stop) return;
        if (atomic_exchange(&tapped, false) && !on_tap(s)) return;
        if (p[0].revents) {
            int type = ws_recv(&s->ws, 0);
            if (type == WS_CLOSED) {
                /* 1000/1001: server chủ động kết thúc (hết giờ chờ, đăng ký xong, tắt máy chủ) */
                log_line("thoại: server đóng phiên, mã %d", s->ws.close_code);
                if (s->ws.close_code != 1000 && s->ws.close_code != 1001) model_fault(FAULT_LOST, tr("Mất kết nối tới server."));
                return;
            }
            if (type == WS_TEXT && !on_text(s)) return;
            if (checking) return;              /* chưa đăng ký: sang chờ nhập mã */
            if (type == WS_BINARY && !s->discard && model_current() == VOICE_SPEAKING) speaker_push(s->ws.buf, (int)s->ws.len);
        }
        if (!send_reply(s, mcp_take())) return;
        if (s->resume && speaker_idle() && !next_turn(s)) return;
        if (!send_mic(s)) return;
        int limit = model_current() == VOICE_LISTENING && player_waiting() ? WAKE_QUIET_S : s->quiet_limit;       /* đừng để nhạc im lâu */
        if (model_current() != VOICE_SPEAKING && now_s() - s->last_activity > limit) return;
    }
}

/* Chờ lúc rảnh. Trả true nếu được đánh thức bằng giọng nói (micro đang thu tiếp), false nếu do chạm */
static bool wait_start(bool has_wake_word)
{
    bool armed = false;
    time_t retry_at = 0, check_at = 0;
    for (;;) {
        if (checking && now_s() >= check_at) {
            mic_set(MIC_OFF);
            armed = false;
            check_server();
            check_at = now_s() + CHECK_EVERY_S;
        }
        if (!checking) check_at = 0;
        bool want = has_wake_word && wake_on && !checking && !player_busy();
        if (armed && !want) { mic_set(MIC_OFF); armed = false; }
        if (!armed && want && speaker_idle() && now_s() >= retry_at) { mic_set(MIC_WAKE); armed = true; }
        struct pollfd p = { .fd = wake[0], .events = POLLIN };
        poll(&p, 1, checking || (want && !armed) ? 1000 : -1);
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
        model_fault(FAULT_NONE, "");
        begin();
        player_hold(HOLD_VOICE, true);
        static session_t s;
        memset(&s, 0, sizeof(s));
        s.quiet_limit = woken || asked.n ? WAKE_QUIET_S : QUIET_LIMIT_S;
        s.ws.fd = -1;
        char code[32] = "";
        const char *err = open_session(&s, code, sizeof(code));
        if (code[0]) checking = true;
        else if (!err) converse(&s);
        else if (!tapped && (!asked.n || asked.read)) model_fault(fault, err);
        if (asked.read) model_read(-1);
        tapped = false;                        /* chạm trong lúc đang nối = hủy */
        mic_set(MIC_OFF);
        speaker_abort();
        ws_close(&s.ws);
        model_state(VOICE_IDLE);
        player_hold(HOLD_VOICE, false);
    }
    return NULL;
}

void voice_start(void)
{
    signal(SIGPIPE, SIG_IGN);
    if (pipe(wake)) { log_line("thoại: không tạo được pipe"); return; }
    for (int i = 0; i < 2; i++) {
        fcntl(wake[i], F_SETFL, O_NONBLOCK);
        fcntl(wake[i], F_SETFD, FD_CLOEXEC);
    }
    wake_on = store_get_int("wake_word", 1) != 0;
    mic_start(wake_up);
    speaker_start(wake_up);
    player_start(wake_up);
    pthread_t t;
    if (pthread_create(&t, NULL, session_thread, NULL) == 0) pthread_detach(t);
}
