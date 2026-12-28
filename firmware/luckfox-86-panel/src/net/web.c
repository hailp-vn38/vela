#include "web.h"
#include "cJSON.h"
#include "lang.h"
#include "log.h"
#include "storage.h"
#include "web_http.h"
#include <arpa/inet.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

#define TOKEN 65
#define COOKIE "panel_session"
#define COOKIE_DAYS 90
#define TRIES 5                               /* sai từng này lần thì khóa; mỗi lần khóa sau dài gấp đôi, tối đa khoảng một giờ */
#ifndef LOCK_S
#define LOCK_S 60
#endif
#define RETRY_S 30
#ifndef APPLY_S
#define APPLY_S 3                             /* chờ luồng giao diện nhận lệnh */
#endif
#define HEAD "X-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nReferrer-Policy: no-referrer\r\n" \
             "Content-Security-Policy: default-src 'self'; img-src 'self' data:; base-uri 'none'; form-action 'none'; frame-ancestors 'none'\r\nConnection: close\r\n"

extern const unsigned char web_html_data[], web_js_data[], web_en_data[], web_css_data[];
extern const size_t web_html_size, web_js_size, web_en_size, web_css_size;

static struct { const char *uri, *type; const void *data; size_t size; } file[2];      /* web_add_file() */
static int files;
static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
static char pin[WEB_PIN], token[TOKEN];       /* mọi trình duyệt đã nhập đúng mã dùng chung một token */
static pthread_mutex_t one_change = PTHREAD_MUTEX_INITIALIZER;     /* trình duyệt gửi cùng lúc thì lần lượt từng cái */
static pthread_cond_t published = PTHREAD_COND_INITIALIZER;
static web_change_t change;
static cJSON *action;                         /* lệnh đang chờ; NULL thì lệnh chờ là change */
static const char *action_error;
static enum { IDLE, WAITING, TAKEN } change_state;
static char *latest;
static int wrong, locks;
static double locked_until;
static atomic_bool enabled = true;
static atomic_int state, port;

static double uptime(void)
{
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (double)t.tv_sec + (double)t.tv_nsec / 1e9;
}

/* ---- mã PIN ---- */

static bool make_secret(void)
{
    unsigned char b[(TOKEN - 1) / 2];
    uint32_t n;
    FILE *f = fopen("/dev/urandom", "rb");
    bool ok = f && fread(b, sizeof(b), 1, f) == 1 && fread(&n, sizeof(n), 1, f) == 1;
    if (f) fclose(f);
    if (!ok) { log_line("web: không lấy được số ngẫu nhiên"); return false; }
    snprintf(pin, sizeof(pin), "%06u", (unsigned)(n % 1000000));
    for (size_t i = 0; i < sizeof(b); i++) snprintf(token + 2 * i, 3, "%02x", b[i]);
    wrong = locks = 0;
    locked_until = 0;
    store_set_str("web_token", token);
    store_set_str("web_pin", pin);
    return true;
}

bool web_new_pin(void)
{
    pthread_mutex_lock(&lock);
    bool ok = make_secret();
    pthread_mutex_unlock(&lock);
    return ok;
}

void web_pin(char out[WEB_PIN])
{
    pthread_mutex_lock(&lock);
    strcpy(out, pin);
    pthread_mutex_unlock(&lock);
}

static bool same(const char *a, const char *b, size_t n)          /* thời gian so không phụ thuộc chỗ khác nhau */
{
    unsigned char d = 0;
    for (size_t i = 0; i < n; i++) d |= (unsigned char)(a[i] ^ b[i]);
    return !d;
}

/* ---- trả lời ---- */

int web_reply(struct mg_connection *c, int code, const char *type, const char *extra, const void *body, size_t n)
{
    mg_printf(c, "HTTP/1.1 %d %s\r\n" HEAD "%s%sContent-Type: %s\r\nContent-Length: %zu\r\n\r\n", code, mg_get_response_code_text(c, code),
              strstr(extra, "Cache-Control:") ? "" : "Cache-Control: no-store\r\n", extra, type, n);
    mg_write(c, body, n);
    return code;
}

int web_reply_json(struct mg_connection *c, int code, const char *extra, const char *json) { return web_reply(c, code, "application/json", extra, json, strlen(json)); }

/* Chỉ nhận Host là địa chỉ IP: trang web lạ trỏ tên miền của nó vào panel thì bị từ chối */
static bool good_host(const char *host)
{
    char ip[64];
    struct in_addr a;
    if (!host || strlen(host) >= sizeof(ip)) return false;
    strcpy(ip, host);
    ip[strcspn(ip, ":")] = 0;
    return !strcmp(ip, "localhost") || inet_pton(AF_INET, ip, &a) == 1;
}

/* Lệnh phải đến từ chính trang của panel */
static bool good_origin(struct mg_connection *c, const char *host)
{
    const char *origin = mg_get_header(c, "Origin");
    return !origin || (!strncmp(origin, "http://", 7) && !strcmp(origin + 7, host));
}

static bool logged_in(struct mg_connection *c)
{
    char got[TOKEN];
    const char *cookies = mg_get_header(c, "Cookie");
    if (!cookies || mg_get_cookie(cookies, COOKIE, got, sizeof(got)) != TOKEN - 1) return false;
    pthread_mutex_lock(&lock);
    bool ok = token[0] && same(got, token, TOKEN - 1);
    pthread_mutex_unlock(&lock);
    return ok;
}

cJSON *web_read_json(struct mg_connection *c)
{
    char body[1024];
    long long want = mg_get_request_info(c)->content_length;
    if (want < 1 || want >= (long long)sizeof(body)) return NULL;
    int n = 0, got;
    while (n < (int)want && (got = mg_read(c, body + n, (size_t)(want - n))) > 0) n += got;
    body[n] = 0;
    cJSON *o = cJSON_Parse(body);
    if (cJSON_IsObject(o)) return o;
    cJSON_Delete(o);
    return NULL;
}

static int bad_request(struct mg_connection *c) { return web_reply_json(c, 400, "", "{\"error\":\"bad_request\"}"); }

static int login(struct mg_connection *c)
{
    char extra[192] = "", out[64];
    cJSON *o = web_read_json(c);
    if (!o) return bad_request(c);
    const char *typed = cJSON_GetStringValue(cJSON_GetObjectItemCaseSensitive(o, "pin"));
    int code = 401;
    pthread_mutex_lock(&lock);
    double now = uptime();
    if (now >= locked_until && pin[0] && typed && strlen(typed) == WEB_PIN - 1 && same(typed, pin, WEB_PIN - 1)) {
        wrong = locks = 0;
        code = 200;
        snprintf(extra, sizeof(extra), "Set-Cookie: " COOKIE "=%s; Path=/; Max-Age=%d; HttpOnly; SameSite=Strict\r\n", token, COOKIE_DAYS * 86400);
        strcpy(out, "{}");
    } else {
        if (now >= locked_until && ++wrong >= TRIES) {
            locked_until = now + (LOCK_S << (locks < 6 ? locks : 6));
            locks++;
            wrong = 0;
            log_line("web: nhập sai mã PIN nhiều lần, tạm khóa");
        }
        if (now < locked_until) code = 429;
        if (code == 429) snprintf(out, sizeof(out), "{\"error\":\"locked\",\"seconds\":%d}", (int)(locked_until - now) + 1);
        else snprintf(out, sizeof(out), "{\"error\":\"wrong_pin\",\"left\":%d}", TRIES - wrong);
    }
    pthread_mutex_unlock(&lock);
    cJSON_Delete(o);
    return web_reply_json(c, code, extra, out);
}

static int status(struct mg_connection *c)
{
    pthread_mutex_lock(&lock);
    char *s = latest ? strdup(latest) : NULL;
    pthread_mutex_unlock(&lock);
    int code = s ? web_reply_json(c, 200, "", s) : web_reply_json(c, 503, "", "{\"error\":\"starting\"}");
    free(s);
    return code;
}

/* Tên lạ hoặc giá trị ngoài khoảng thì từ chối cả lệnh, không áp dụng một nửa */
static bool parse_change(const cJSON *o, web_change_t *out)
{
    enum { SWITCH = -1 };                     /* max: nhận true hoặc false thay cho số */
    const struct { const char *name; int min, max, *to; } FIELD[] = {
        { "volume", 0, 100, &out->volume }, { "brightness", 5, 100, &out->brightness }, { "idle", 15, 600, &out->idle },
        { "saver_day", 5, 100, &out->saver_day }, { "saver_night", 5, 100, &out->saver_night }, { "text_size", 0, 3, &out->text_size },
        { "wake_word", 0, SWITCH, &out->wake_word }, { "chime", 0, SWITCH, &out->chime }, { "quiet_nightly", 0, SWITCH, &out->quiet_nightly },
        { "quiet_from", 0, 1439, &out->quiet_from }, { "quiet_to", 0, 1439, &out->quiet_to }, { "saver_photos", 0, 2, &out->saver_photos }, { "saver_every", 10, 86400, &out->saver_every }, { "english", 0, SWITCH, &out->english }, { "theme", 0, 1, &out->theme } };
    const cJSON *v;
    *out = (web_change_t){ WEB_KEEP, WEB_KEEP, WEB_KEEP, WEB_KEEP, WEB_KEEP, WEB_KEEP, WEB_KEEP, WEB_KEEP, WEB_KEEP, WEB_KEEP, WEB_KEEP, WEB_KEEP, WEB_KEEP, WEB_KEEP, WEB_KEEP };
    cJSON_ArrayForEach(v, o) {
        size_t i = 0;
        while (i < sizeof(FIELD) / sizeof(*FIELD) && strcmp(v->string, FIELD[i].name)) i++;
        if (i == sizeof(FIELD) / sizeof(*FIELD)) return false;
        if (FIELD[i].max == SWITCH) {
            if (!cJSON_IsBool(v)) return false;
            *FIELD[i].to = cJSON_IsTrue(v);
            continue;
        }
        if (!cJSON_IsNumber(v) || v->valuedouble != v->valueint) return false;
        bool never = FIELD[i].to == &out->idle && !v->valueint;      /* 0: không nghỉ màn */
        if (!never && (v->valueint < FIELD[i].min || v->valueint > FIELD[i].max)) return false;
        *FIELD[i].to = v->valueint;
    }
    return o->child != NULL;
}

/* Đưa want hoặc act (giữ luôn) cho luồng giao diện, chờ nó làm xong rồi trả số liệu mới */
static int on_panel(struct mg_connection *c, web_change_t want, cJSON *act)
{
    struct timespec until;
    pthread_mutex_lock(&one_change);
    pthread_mutex_lock(&lock);
    change = want;
    action = act;
    action_error = NULL;
    change_state = WAITING;
    clock_gettime(CLOCK_REALTIME, &until);
    until.tv_sec += APPLY_S;
    while (change_state != IDLE && !pthread_cond_timedwait(&published, &lock, &until)) {}
    while (change_state == TAKEN) pthread_cond_wait(&published, &lock);        /* đã nhận thì chắc chắn làm: báo hỏng là người dùng gửi lại lần nữa */
    bool done = change_state == IDLE;
    change_state = IDLE;                      /* quá giờ: bỏ lệnh, kẻo nó được áp dụng sau khi đã báo hỏng */
    cJSON_Delete(action);
    action = NULL;
    const char *error = action_error;
    pthread_mutex_unlock(&lock);
    pthread_mutex_unlock(&one_change);
    if (done && !error) return status(c);
    char out[64];
    snprintf(out, sizeof(out), "{\"error\":\"%s\"}", done ? error : "busy");
    return web_reply_json(c, !done ? 503 : strcmp(error, "bad_request") ? 409 : 400, "", out);
}

static int settings(struct mg_connection *c)
{
    web_change_t want;
    cJSON *o = web_read_json(c);
    bool ok = o && parse_change(o, &want);
    cJSON_Delete(o);
    return ok ? on_panel(c, want, NULL) : bad_request(c);
}

static int do_action(struct mg_connection *c)
{
    cJSON *o = web_read_json(c);
    return o ? on_panel(c, (web_change_t){ 0 }, o) : bad_request(c);
}

static int handle(struct mg_connection *c)
{
    const struct mg_request_info *r = mg_get_request_info(c);
    const char *uri = r->local_uri ? r->local_uri : "", *host = mg_get_header(c, "Host");
    bool get = !strcmp(r->request_method, "GET"), post = !strcmp(r->request_method, "POST");
    if (!good_host(host)) return web_reply_json(c, 403, "", "{\"error\":\"bad_host\"}");
    if (!get && !good_origin(c, host)) return web_reply_json(c, 403, "", "{\"error\":\"bad_origin\"}");
    if (get && !strcmp(uri, "/")) return web_reply(c, 200, "text/html; charset=utf-8", "", web_html_data, web_html_size);
    if (get && !strcmp(uri, "/app.js")) return web_reply(c, 200, "text/javascript; charset=utf-8", "", web_js_data, web_js_size);
    if (get && !strcmp(uri, "/en.js")) return web_reply(c, 200, "text/javascript; charset=utf-8", "", web_en_data, web_en_size);
    if (get && !strcmp(uri, "/style.css")) return web_reply(c, 200, "text/css; charset=utf-8", "", web_css_data, web_css_size);
    for (int i = 0; get && i < files; i++) if (!strcmp(uri, file[i].uri)) return web_reply(c, 200, file[i].type, "Cache-Control: max-age=604800\r\n", file[i].data, file[i].size);
    if (post && !strcmp(uri, "/api/login")) return login(c);
    if (!strncmp(uri, "/api/", 5) && !logged_in(c)) return web_reply_json(c, 401, "", lang_get() == LANG_EN ? "{\"error\":\"login\",\"lang\":\"en\"}" : "{\"error\":\"login\",\"lang\":\"vi\"}");
    if (get && !strcmp(uri, "/api/status")) return status(c);
    if (post && !strcmp(uri, "/api/settings")) return settings(c);
    if (post && !strcmp(uri, "/api/action")) return do_action(c);
    if (post && !strcmp(uri, "/api/songs")) return web_music(c);
    if (!strncmp(uri, "/api/place", 10)) {
        int code = web_place(c, r->request_method, uri);
        if (code) return code;
    }
    if (!strncmp(uri, "/api/photos", 11)) {
        int code = web_album(c, r->request_method, uri + 11);
        if (code) return code;
    }
    return web_reply_json(c, 404, "", "{\"error\":\"not_found\"}");
}

/* ---- mở, đóng cổng ---- */

static int log_message(const struct mg_connection *c, const char *text) { (void)c; log_line("web: %s", text); return 1; }

static struct mg_context *listen_on(int p)
{
    char ports[8];
    const char *options[] = { "listening_ports", ports, "num_threads", "4", "request_timeout_ms", "5000", NULL };
    const struct mg_callbacks cb = { .begin_request = handle, .log_message = log_message };
    snprintf(ports, sizeof(ports), "%d", p);
    struct mg_context *m = mg_start(&cb, NULL, options);
    if (m) port = p;
    return m;
}

static struct mg_context *open_port(void)
{
    const char *e = getenv("PANEL_WEB_PORT");
    if (e) return listen_on(atoi(e));
#ifdef APP_BOARD
    struct mg_context *m = listen_on(80);
    if (m) return m;
#endif
    return listen_on(8080);
}

/* mg_stop() chờ các yêu cầu dở dang nên không chạy trên luồng giao diện */
static void *keeper(void *unused)
{
    (void)unused;
    struct mg_context *m = NULL;
    double next = 0;
    for (;; usleep(200 * 1000)) {
        if (enabled && !m && uptime() >= next) {
            state = WEB_STARTING;
            m = open_port();
            state = m ? WEB_ON : WEB_FAILED;
            next = uptime() + RETRY_S;
            log_line(m ? "web: mở ở cổng %d" : "web: không mở được cổng", (int)port);
        } else if (!enabled) {
            state = WEB_OFF;
            port = 0;
            next = 0;
            if (m) { mg_stop(m); m = NULL; log_line("web: đã tắt"); }
        }
    }
    return NULL;
}

void web_add_file(const char *uri, const char *type, const void *data, size_t size)
{
    if (files == sizeof(file) / sizeof(*file)) return;
    file[files].uri = uri;
    file[files].type = type;
    file[files].data = data;
    file[files++].size = size;
}

void web_start(void)
{
    pthread_t t;
    pthread_mutex_lock(&lock);
    store_get_str("web_pin", pin, sizeof(pin));
    store_get_str("web_token", token, sizeof(token));
    bool ok = (strlen(pin) == WEB_PIN - 1 && strlen(token) == TOKEN - 1) || make_secret();
    pthread_mutex_unlock(&lock);
    enabled = store_get_int("web_on", 1) != 0;
    state = !ok ? WEB_FAILED : enabled ? WEB_STARTING : WEB_OFF;
    if (ok && !pthread_create(&t, NULL, keeper, NULL)) pthread_detach(t);
}

web_state_t web_state(void) { return (web_state_t)state; }
int web_port(void) { return port; }
bool web_enabled(void) { return enabled; }
void web_set_enabled(bool on) { enabled = on; store_set_int("web_on", on); }

bool web_take(web_change_t *out)
{
    pthread_mutex_lock(&lock);
    bool has = change_state == WAITING && !action;
    if (has) { *out = change; change_state = TAKEN; }
    pthread_mutex_unlock(&lock);
    return has;
}

cJSON *web_take_action(void)
{
    pthread_mutex_lock(&lock);
    cJSON *a = change_state == WAITING ? action : NULL;
    if (a) { action = NULL; change_state = TAKEN; }
    pthread_mutex_unlock(&lock);
    return a;
}

void web_action_result(const char *error)
{
    pthread_mutex_lock(&lock);
    if (change_state == TAKEN) action_error = error;
    pthread_mutex_unlock(&lock);
}

void web_publish(char *s)
{
    pthread_mutex_lock(&lock);
    free(latest);
    latest = s;
    if (change_state == TAKEN) { change_state = IDLE; pthread_cond_signal(&published); }
    pthread_mutex_unlock(&lock);
}
