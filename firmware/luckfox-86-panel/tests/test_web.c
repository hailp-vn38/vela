#include "album.h"
#include "cJSON.h"
#include "player.h"
#include "storage.h"
#include "tcp.h"
#include "weather.h"
#include "web.h"
#include <pthread.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <unistd.h>

static int fails, port;
#define CHECK(c) do { if (!(c)) { printf("FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); fails++; } } while (0)

static char out[65536];

/* Trả mã HTTP, cả phản hồi nằm trong out; -1 nếu không nối được */
static int ask(const char *line, const char *host, const char *headers, const char *body)
{
    char req[2048];
    int fd = tcp_dial("127.0.0.1", port, 1000), code = -1;
    if (fd < 0) return -1;
    int n = snprintf(req, sizeof(req), "%s HTTP/1.1\r\nHost: %s\r\n%sContent-Length: %zu\r\n\r\n%s", line, host, headers, strlen(body), body);
    tcp_send_all(fd, req, (size_t)n);
    size_t len = 0;
    ssize_t r;
    while (len < sizeof(out) - 1 && (r = recv(fd, out + len, sizeof(out) - 1 - len, 0)) > 0) len += (size_t)r;
    out[len] = 0;
    close(fd);
    sscanf(out, "HTTP/%*s %d", &code);
    return code;
}

static int login(const char *pin, const char *origin)
{
    char body[64], headers[96] = "";
    snprintf(body, sizeof(body), "{\"pin\":\"%s\"}", pin);
    if (origin) snprintf(headers, sizeof(headers), "Origin: %s\r\n", origin);
    return ask("POST /api/login", "192.168.1.88", headers, body);
}

static bool wait_for(web_state_t s)
{
    for (int i = 0; i < 500 && web_state() != s; i++) usleep(20000);
    return web_state() == s;
}

static int send_photo(const char *home, const char *headers, size_t pixels, const char *thumb, size_t cut)
{
    static char body[ALBUM_BYTES + 64];
    char head[512];
    size_t n = pixels + strlen(thumb), len = 0;
    int fd = tcp_dial("127.0.0.1", port, 1000), code = -1;
    if (fd < 0) return -1;
    memset(body, 7, pixels);
    memcpy(body + pixels, thumb, strlen(thumb));
    snprintf(head, sizeof(head), "POST /api/photos HTTP/1.1\r\nHost: %s\r\n%sContent-Length: %zu\r\n\r\n", home, headers, n);
    tcp_send_all(fd, head, strlen(head));
    tcp_send_all(fd, body, n - cut);
    if (cut) shutdown(fd, SHUT_WR);
    ssize_t r;
    while (len < sizeof(out) - 1 && (r = recv(fd, out + len, sizeof(out) - 1 - len, 0)) > 0) len += (size_t)r;
    out[len] = 0;
    close(fd);
    sscanf(out, "HTTP/%*s %d", &code);
    return code;
}

static void photos(const char *home, const char *cookie)
{
    static const char JPEG[] = "\xff\xd8\xff-anh-nho";
    char evil[256];
    album_init();
    CHECK(ask("GET /api/photos", home, "", "") == 401 && ask("GET /api/photos/1/thumb", home, "", "") == 401 && ask("DELETE /api/photos/1", home, "", "") == 401);
    CHECK(ask("GET /api/photos", home, cookie, "") == 200 && strstr(out, "\"photos\":[]"));
    CHECK(send_photo(home, "", ALBUM_BYTES, JPEG, 0) == 401);        /* từ chối mà không đọc thân: bên gửi vẫn nhận được câu trả lời */
    CHECK(send_photo(home, cookie, ALBUM_BYTES, JPEG, 0) == 200 && strstr(out, "{\"id\":1}"));
    CHECK(send_photo(home, cookie, ALBUM_BYTES, "<html>", 0) == 500);
    send_photo(home, cookie, ALBUM_BYTES, JPEG, 1000);        /* đứt giữa chừng */
    CHECK(ask("POST /api/photos", home, cookie, "ngan") == 400);
    CHECK(ask("GET /api/photos", home, cookie, "") == 200 && strstr(out, "\"photos\":[1]"));
    CHECK(ask("GET /api/photos/1/thumb", home, cookie, "") == 200 && strstr(out, "image/jpeg") && strstr(out, "-anh-nho"));
    CHECK(ask("PUT /api/photos/1/chosen", home, cookie, "") == 200 && album_chosen(1) && ask("PUT /api/photos/9/chosen", home, cookie, "") == 404);
    CHECK(ask("GET /api/photos", home, cookie, "") == 200 && strstr(out, "\"chosen\":[1]"));
    CHECK(ask("PUT /api/photos/1/chosen", home, "", "") == 401 && ask("POST /api/photos/1/chosen", home, cookie, "") == 404);
    CHECK(ask("DELETE /api/photos/1/chosen", home, cookie, "") == 200 && !album_chosen(1) && album_count() == 1);
    CHECK(ask("GET /api/photos/9/thumb", home, cookie, "") == 404 && ask("GET /api/photos/../web_pin", home, cookie, "") == 404);
    snprintf(evil, sizeof(evil), "%sOrigin: http://xau.example\r\n", cookie);
    CHECK(ask("DELETE /api/photos/1", home, evil, "") == 403 && album_count() == 1);
    CHECK(ask("DELETE /api/photos/1", home, cookie, "") == 200 && album_count() == 0);
    CHECK(ask("DELETE /api/photos/1", home, cookie, "") == 404);
}

/* Thay luồng giao diện: nhận lệnh rồi đưa số liệu mới */
static atomic_bool serving;
static atomic_int taken;
static web_change_t seen;
static char did[32];
static void *panel(void *unused)
{
    (void)unused;
    while (serving) {
        if (web_take(&seen)) {
            char s[64];
            taken++;
            snprintf(s, sizeof(s), "{\"applied\":%d}", seen.volume);
            web_publish(strdup(s));
        }
        cJSON *a = web_take_action();
        if (a) {
            const char *name = cJSON_GetStringValue(cJSON_GetObjectItemCaseSensitive(a, "action"));
            snprintf(did, sizeof(did), "%s", name ? name : "");
            if (name && !strcmp(name, "slow")) usleep(1500 * 1000);         /* lâu hơn APPLY_S = 1 của bản test */
            web_action_result(!name ? "bad_request" : !strcmp(name, "day") ? "full" : NULL);
            cJSON_Delete(a);
            web_publish(strdup("{\"acted\":1}"));
        }
        usleep(5000);
    }
    return NULL;
}

static void change_settings(const char *home, const char *cookie)
{
    pthread_t t;
    web_change_t late;
    static const char *const BAD[] = { "", "[]", "{}", "5", "{\"volume\":101}", "{\"volume\":-1}", "{\"volume\":\"5\"}", "{\"volume\":5.5}", "{\"brightness\":0}",
                                       "{\"idle\":5}", "{\"idle\":601}", "{\"saver_day\":4}", "{\"saver_night\":101}", "{\"wake_word\":1}", "{\"chime\":\"true\"}", "{\"volume\":true}", "{\"english\":1}", "{\"text_size\":4}", "{\"theme\":3}", "{\"quiet_from\":1440}", "{\"quiet_to\":-1}", "{\"quiet_to\":\"06:00\"}", "{\"text_size\":true}", "{\"volume\":5,\"web_pin\":1}" };
    serving = true;
    pthread_create(&t, NULL, panel, NULL);
    CHECK(ask("POST /api/settings", home, "", "{\"volume\":5}") == 401);
    for (size_t i = 0; i < sizeof(BAD) / sizeof(*BAD); i++) if (ask("POST /api/settings", home, cookie, BAD[i]) != 400) { printf("FAIL: nhận %s\n", BAD[i]); fails++; }
    CHECK(taken == 0);
    CHECK(ask("POST /api/settings", home, cookie, "{\"volume\":35}") == 200 && strstr(out, "{\"applied\":35}"));
    CHECK(taken == 1 && seen.volume == 35 && seen.brightness == WEB_KEEP && seen.idle == WEB_KEEP && seen.saver_day == WEB_KEEP);
    CHECK(ask("POST /api/settings", home, cookie, "{\"idle\":0,\"saver_day\":5,\"saver_night\":100,\"brightness\":50}") == 200);
    CHECK(seen.volume == WEB_KEEP && seen.idle == 0 && seen.saver_day == 5 && seen.saver_night == 100 && seen.brightness == 50);
    CHECK(seen.wake_word == WEB_KEEP && seen.chime == WEB_KEEP && seen.quiet_nightly == WEB_KEEP);
    CHECK(ask("POST /api/settings", home, cookie, "{\"wake_word\":false,\"chime\":true}") == 200);
    CHECK(seen.wake_word == 0 && seen.chime == 1 && seen.quiet_nightly == WEB_KEEP && seen.volume == WEB_KEEP);
    CHECK(ask("POST /api/settings", home, cookie, "{\"saver_photos\":2,\"saver_every\":300}") == 200 && seen.saver_photos == 2 && seen.saver_every == 300 && seen.quiet_nightly == WEB_KEEP);
    CHECK(ask("POST /api/settings", home, cookie, "{\"quiet_nightly\":true}") == 200 && seen.quiet_nightly == 1);
    CHECK(ask("POST /api/settings", home, cookie, "{\"saver_photos\":3}") == 400 && ask("POST /api/settings", home, cookie, "{\"saver_every\":0}") == 400);
    CHECK(ask("POST /api/settings", home, cookie, "{\"english\":true}") == 200 && seen.english == 1 && seen.saver_photos == WEB_KEEP);
    CHECK(ask("POST /api/settings", home, cookie, "{\"text_size\":3}") == 200 && seen.text_size == 3 && seen.english == WEB_KEEP && seen.theme == WEB_KEEP);
    CHECK(ask("POST /api/settings", home, cookie, "{\"theme\":2}") == 200 && seen.theme == 2 && seen.text_size == WEB_KEEP);
    CHECK(ask("POST /api/settings", home, cookie, "{\"quiet_from\":0,\"quiet_to\":1439}") == 200 && seen.quiet_from == 0 && seen.quiet_to == 1439 && seen.quiet_nightly == WEB_KEEP);
    int before = taken;
    CHECK(ask("POST /api/action", home, "", "{\"action\":\"x\"}") == 401 && ask("POST /api/action", home, cookie, "[]") == 400 && !did[0]);
    CHECK(ask("POST /api/action", home, cookie, "{\"action\":\"x\"}") == 200 && strstr(out, "{\"acted\":1}") && !strcmp(did, "x"));
    CHECK(ask("POST /api/action", home, cookie, "{\"action\":\"day\"}") == 409 && strstr(out, "{\"error\":\"full\"}"));
    CHECK(ask("POST /api/action", home, cookie, "{\"action\":1}") == 400 && taken == before);
    CHECK(ask("POST /api/settings", home, cookie, "{\"volume\":36}") == 200 && seen.volume == 36);      /* lỗi của lệnh trước không dính sang */
    CHECK(ask("POST /api/action", home, cookie, "{\"action\":\"slow\"}") == 200);           /* đã nhận thì không được báo hỏng */
    serving = false;
    pthread_join(t, NULL);
    CHECK(ask("POST /api/action", home, cookie, "{\"action\":\"x\"}") == 503 && !web_take_action());
    CHECK(ask("POST /api/settings", home, cookie, "{\"volume\":70}") == 503 && !web_take(&late));       /* báo hỏng rồi thì không được áp dụng nữa */
    web_publish(strdup("{\"volume\":40}"));
}

static void *search_on_panel(void *unused) { (void)unused; usleep(400 * 1000); weather_search("Huế"); return NULL; }

static void places(const char *home, const char *cookie)
{
    char now[64];
    pthread_t t;
    place_t found[WX_FOUND];
    static const char *const BAD[] = { "", "{}", "{\"name\":\"Huế\"}", "{\"name\":\" \",\"lat\":1,\"lon\":1}", "{\"name\":\"a\\nb\",\"lat\":1,\"lon\":1}",
                                       "{\"name\":\"Huế\",\"lat\":91,\"lon\":1}", "{\"name\":\"Huế\",\"lat\":1,\"lon\":\"2\"}",
                                       "{\"name\":\"0123456789012345678901234567890123456789012345678901234567890123\",\"lat\":1,\"lon\":1}" };
    for (size_t i = 0; i < sizeof(BAD) / sizeof(*BAD); i++) if (ask("PUT /api/place", home, cookie, BAD[i]) != 400) { printf("FAIL: nhận %s\n", BAD[i]); fails++; }
    CHECK(ask("POST /api/places", home, cookie, "{\"name\":\" \"}") == 400 && ask("GET /api/places", home, cookie, "") == 404);
    int first = weather_search("Hà Nội"), second = weather_search("Huế");
    CHECK(weather_found(first, found) == -3 && weather_found(second, found) == -1);
    pthread_create(&t, NULL, search_on_panel, NULL);         /* panel tìm chen ngang: không được trả kết quả của panel */
    CHECK(ask("POST /api/places", home, cookie, "{\"name\":\"Đà Lạt\"}") == 503);
    pthread_join(t, NULL);
    CHECK(ask("PUT /api/place", home, "", "{\"name\":\"Huế\",\"lat\":16.46,\"lon\":107.6}") == 401 && !weather_place(now, sizeof(now)));
    CHECK(ask("PUT /api/place", home, cookie, "{\"name\":\"Huế\",\"lat\":16.46,\"lon\":107.6}") == 200 && weather_place(now, sizeof(now)) && !strcmp(now, "Huế"));
}

/* Trình phát giả */
static char query[128];
static int polls;
void player_search(finder_t who, const char *q) { snprintf(query, sizeof(query), "%s", who == FIND_WEB ? q : "sai chỗ"); polls = 0; }
int player_found(finder_t who, track_t *found)
{
    if (who != FIND_WEB || polls++ < 2) return -1;
    if (!strcmp(query, "mat mang")) return -2;
    found[0] = (track_t){ "m1", "Bài \"mưa\"", "Ca sĩ", 200 };
    return !strcmp(query, "mưa");
}

static void songs(const char *home, const char *cookie)
{
    CHECK(ask("POST /api/songs", home, "", "{\"query\":\"mua\"}") == 401);
    CHECK(ask("POST /api/songs", home, cookie, "") == 400 && ask("POST /api/songs", home, cookie, "{\"query\":\" \"}") == 400);
    CHECK(ask("POST /api/songs", home, cookie, "{\"query\":\"a\\nb\"}") == 400);
    CHECK(ask("POST /api/songs", home, cookie, "{\"query\":\"mưa\"}") == 200 && strstr(out, "{\"id\":\"m1\",\"title\":\"Bài \\\"mưa\\\"\",\"artist\":\"Ca sĩ\",\"seconds\":200}"));
    CHECK(ask("POST /api/songs", home, cookie, "{\"query\":\"khong co\"}") == 200 && strstr(out, "{\"songs\":[]}"));
    CHECK(ask("POST /api/songs", home, cookie, "{\"query\":\"mat mang\"}") == 502 && strstr(out, "offline"));
}

int main(void)
{
    const char *home = "192.168.1.88";
    char pin[WEB_PIN], wrong[WEB_PIN], old[WEB_PIN], cookie[160];
    port = atoi(getenv("PANEL_WEB_PORT"));
    web_add_file("/font.ttf", "font/ttf", "chu", 3);
    web_start();
    CHECK(wait_for(WEB_ON) && web_port() == port);
    web_pin(pin);
    CHECK(strlen(pin) == 6 && strspn(pin, "0123456789") == 6);
    strcpy(wrong, pin);
    wrong[5] = wrong[5] == '0' ? '1' : '0';

    /* trang tĩnh ai cũng lấy được, số liệu thì không */
    CHECK(ask("GET /", home, "", "") == 200 && strstr(out, "<!doctype html>") && strstr(out, "Content-Security-Policy"));
    CHECK(ask("GET /app.js", home, "", "") == 200 && ask("GET /style.css", home, "", "") == 200 && ask("GET /en.js", home, "", "") == 200);
    CHECK(ask("GET /font.ttf", home, "", "") == 200 && strstr(out, "max-age=604800") && !strstr(out, "no-store") && strstr(out, "\r\n\r\nchu"));
    web_publish(strdup("{\"volume\":40}"));
    CHECK(ask("GET /api/status", home, "", "") == 401 && !strstr(out, "volume"));
    CHECK(ask("GET /api/khac", home, "", "") == 401);
    CHECK(ask("GET /../../etc/passwd", home, "", "") != 200);

    /* trang web lạ */
    CHECK(ask("GET /", "xau.example", "", "") == 403);
    CHECK(ask("GET /", "192.168.1.88.xau.example", "", "") == 403);
    CHECK(login(pin, "http://xau.example") == 403 && !strstr(out, "Set-Cookie"));

    /* đăng nhập */
    CHECK(ask("POST /api/login", home, "", "") == 400);
    CHECK(ask("POST /api/login", home, "", "{\"pin\":123456}") == 401);
    CHECK(login("", NULL) == 401 && login(wrong, NULL) == 401 && strstr(out, "\"left\":2"));
    CHECK(login(pin, "http://192.168.1.88") == 200 && strstr(out, "HttpOnly; SameSite=Strict"));
    char *set = strstr(out, "panel_session=");
    CHECK(set != NULL);
    if (!set) return 1;
    snprintf(cookie, sizeof(cookie), "Cookie: %.*s\r\n", (int)strcspn(set, ";"), set);
    CHECK(ask("GET /api/status", home, cookie, "") == 200 && strstr(out, "{\"volume\":40}"));
    CHECK(ask("GET /api/khac", home, cookie, "") == 404);
    CHECK(ask("GET /api/status", home, "Cookie: panel_session=\r\n", "") == 401);

    change_settings(home, cookie);
    photos(home, cookie);
    places(home, cookie);
    songs(home, cookie);

    /* sai năm lần thì khóa, kể cả khi sau đó nhập đúng; trình duyệt đã vào thì không ảnh hưởng */
    for (int i = 0; i < 4; i++) CHECK(login(wrong, NULL) == 401);
    CHECK(login(wrong, NULL) == 429 && login(pin, NULL) == 429);
    CHECK(ask("GET /api/status", home, cookie, "") == 200);
    usleep(1200 * 1000);                      /* LOCK_S = 1 trong bản test */
    CHECK(login(pin, NULL) == 200);

    /* đổi mã: phiên cũ và mã cũ hết dùng được; mã mới được lưu */
    strcpy(old, pin);
    CHECK(web_new_pin());
    web_pin(pin);
    CHECK(ask("GET /api/status", home, cookie, "") == 401);
    CHECK(!strcmp(old, pin) || login(old, NULL) == 401);
    store_get_str("web_pin", old, sizeof(old));
    CHECK(!strcmp(old, pin));

    web_set_enabled(false);
    CHECK(wait_for(WEB_OFF) && !web_port());
    for (int i = 0; i < 400 && ask("GET /", home, "", "") != -1; i++) usleep(20000);
    CHECK(ask("GET /", home, "", "") == -1 && store_get_int("web_on", 1) == 0);
    web_set_enabled(true);
    CHECK(wait_for(WEB_ON) && ask("GET /", home, "", "") == 200);
    printf(fails ? "web: %d lỗi\n" : "web: ok\n", fails);
    return fails != 0;
}
