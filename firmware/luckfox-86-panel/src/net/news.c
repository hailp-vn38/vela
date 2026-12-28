#include "news.h"
#include "cJSON.h"
#include "device.h"
#include "http.h"
#include "lang.h"
#include "log.h"
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#define REFRESH_S (10 * 60)
#define RETRY_S 30
#define PHOTO_RETRY_S 60
#define TIMEOUT_MS 15000                      /* server phải tải ảnh từ trang báo rồi mới thu nhỏ */
#define REPLY_MAX (256 * 1024)
#define OLD_S (13 * 3600)                     /* server lấy tin hai lần mỗi ngày, cách nhau 12 giờ */
#define REFUSED 32

/* ---- tính toán thuần ---- */

static void copy_str(const cJSON *o, const char *name, char *out, size_t cap)
{
    const cJSON *v = cJSON_GetObjectItem(o, name);
    size_t n = (size_t)snprintf(out, cap, "%s", cJSON_IsString(v) ? v->valuestring : "");
    if (n < cap) return;
    for (n = cap - 1; n && ((unsigned char)out[n - 1] & 0xC0) == 0x80; n--) {}      /* đừng để lại nửa ký tự UTF-8 */
    if (n && (unsigned char)out[n - 1] >= 0xC0) n--;
    out[n] = 0;
}

static int64_t whole(const cJSON *o, const char *name)
{
    const cJSON *v = cJSON_GetObjectItem(o, name);
    return cJSON_IsNumber(v) ? (int64_t)v->valuedouble : 0;
}

static int newer(const void *a, const void *b)
{
    time_t x = ((const news_topic_t *)a)->item[0].at, y = ((const news_topic_t *)b)->item[0].at;
    return (x < y) - (x > y);
}

int news_parse(const char *json, news_t *out)
{
    cJSON *root = cJSON_Parse(json);
    const cJSON *topics = cJSON_GetObjectItem(root, "topics"), *t, *i;
    int color = 0;
    memset(out, 0, sizeof(*out));
    if (!cJSON_IsArray(topics)) { cJSON_Delete(root); return -1; }
    out->fetched = (time_t)whole(root, "fetched_at");
    cJSON_ArrayForEach(t, topics) {
        if (out->count == NEWS_TOPICS) break;
        news_topic_t *topic = &out->topic[out->count];
        topic->count = 0;
        topic->color = color++;
        copy_str(t, "name", topic->name, sizeof(topic->name));
        cJSON_ArrayForEach(i, cJSON_GetObjectItem(t, "items")) {
            if (topic->count == NEWS_ITEMS) break;
            news_item_t *n = &topic->item[topic->count];
            n->id = whole(i, "id");
            n->at = (time_t)whole(i, "published_at");
            n->found = (time_t)whole(i, "discovered_at");
            n->photo = cJSON_IsTrue(cJSON_GetObjectItem(i, "has_image"));
            copy_str(i, "title", n->title, sizeof(n->title));
            copy_str(i, "source", n->source, sizeof(n->source));
            copy_str(i, "summary", n->summary, sizeof(n->summary));
            if (n->id && n->title[0]) topic->count++;
        }
        if (topic->count) out->count++;
    }
    cJSON_Delete(root);
    qsort(out->topic, (size_t)out->count, sizeof(out->topic[0]), newer);
    return 0;
}

void news_ago(time_t at, time_t now, char *out, size_t cap)
{
    long m = (long)(now - at) / 60;
    if (m < 1) snprintf(out, cap, tr("vừa xong"));
    else if (m < 60) snprintf(out, cap, tr("%ld phút trước"), m);
    else if (m < 24 * 60) snprintf(out, cap, tr("%ld giờ trước"), m / 60);
    else snprintf(out, cap, tr_n("%ld ngày trước", m / 60 / 24), m / 60 / 24);
}

bool news_old(time_t at, time_t now) { return now - at > OLD_S; }

void news_fetched(time_t at, time_t now, char *out, size_t cap)
{
    struct tm t, today, yesterday;
    time_t before = now - 86400;
    if (!at) { snprintf(out, cap, tr("Server chưa lấy tin")); return; }
    localtime_r(&at, &t);
    localtime_r(&now, &today);
    localtime_r(&before, &yesterday);
    if (!news_old(at, now)) snprintf(out, cap, tr("Lấy lúc %02d:%02d"), t.tm_hour, t.tm_min);
    else if (t.tm_yday == today.tm_yday) snprintf(out, cap, tr("Tin từ %02d:%02d"), t.tm_hour, t.tm_min);
    else if (t.tm_yday == yesterday.tm_yday) snprintf(out, cap, tr("Tin từ %02d:%02d hôm qua"), t.tm_hour, t.tm_min);
    else snprintf(out, cap, tr("Tin từ %02d:%02d ngày %d/%d"), t.tm_hour, t.tm_min, t.tm_mday, t.tm_mon + 1);
}

void news_speech(const news_item_t *n, char *out, size_t cap)
{
    size_t len = strlen(n->title);
    const char *stop = len && strchr(".!?", n->title[len - 1]) ? "" : ".";
    snprintf(out, cap, "%s%s%s%s", n->title, stop, n->summary[0] ? " " : "", n->summary);
}

int news_fresh(const news_t *n, time_t seen)
{
    int c = 0;
    for (int t = 0; t < n->count; t++) for (int i = 0; i < n->topic[t].count; i++) c += n->topic[t].item[i].found > seen;
    return c;
}

/* ---- lấy dữ liệu ---- */

static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
static news_t data;
static news_state_t state;
static char reason[96];
static uint32_t version;
static bool again, demo;
static int64_t wanted[NEWS_WANTED];
static struct { int64_t id; uint8_t *px; } slot[NEWS_WANTED];
static struct { int64_t id; double until; } refused[REFUSED];         /* tin không có ảnh dùng được; until 0 = mãi mãi */
static int refused_n;

static double uptime(void)
{
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (double)t.tv_sec + (double)t.tv_nsec / 1e9;
}

/* Địa chỉ /voice/news suy từ địa chỉ OTA, để theo đúng tiền tố đường dẫn người dùng đã đặt. false: chưa đặt server */
static bool news_url(url_t *u)
{
    char addr[SERVER_MAX], url[SERVER_MAX + 40];
    server_address(addr, sizeof(addr));
    if (!addr[0] || server_ota_url(addr, url, sizeof(url)) || url_parse(url, u)) return false;
    char *ota = strstr(u->path, "/ota");
    if (!ota) return false;
    strcpy(ota, "/news");
    return true;
}

static int fetch(const url_t *u, const char *tail, char *out, size_t cap, size_t *len)
{
    char path[320], headers[300];
    snprintf(path, sizeof(path), "%s%s", u->path, tail);
    snprintf(headers, sizeof(headers), "Device-Id: %s\r\nClient-Id: %s\r\n", device_id(), device_client_id());
    return http_get_data(u->host, u->port, path, headers, out, cap, len, TIMEOUT_MS);
}

static bool get_news(const url_t *u, char *reply)
{
    static news_t next;
    size_t len;
    int st = fetch(u, "", reply, REPLY_MAX, &len);
    bool ok = st == 200 && !news_parse(reply, &next);
    if (!ok) log_line("tin tức: chưa lấy được, mã %d", st);
    pthread_mutex_lock(&lock);
    state = ok ? NEWS_READY : NEWS_FAILED;
    if (ok) data = next;
    snprintf(reason, sizeof(reason), "%s", ok ? "" : st < 0 ? "Không kết nối được tới server" : st == 403 ? "Server chưa cho phép thiết bị này" : "Server chưa có phần tin tức");
    version++;
    pthread_mutex_unlock(&lock);
    return ok;
}

/* Gọi khi đang giữ lock */
static int find_slot(int64_t id)
{
    for (int i = 0; i < NEWS_WANTED; i++) if (slot[i].px && slot[i].id == id) return i;
    return -1;
}

static bool is_refused(int64_t id)
{
    for (int i = 0; i < REFUSED; i++) if (refused[i].id == id && (!refused[i].until || uptime() < refused[i].until)) return true;
    return false;
}

static bool is_wanted(int64_t id)
{
    for (int i = 0; i < NEWS_WANTED; i++) if (wanted[i] == id) return true;
    return false;
}

static int64_t next_photo(void)
{
    int64_t id = 0;
    pthread_mutex_lock(&lock);
    for (int i = 0; i < NEWS_WANTED && !id; i++) if (wanted[i] && find_slot(wanted[i]) < 0 && !is_refused(wanted[i])) id = wanted[i];
    pthread_mutex_unlock(&lock);
    return id;
}

static void get_photo(const url_t *u, int64_t id)
{
    char tail[48];
    size_t len = 0, cap = NEWS_PHOTO_SIZE + 2048;               /* thêm chỗ cho phần đầu HTTP */
    uint8_t *px = malloc(cap);
    if (!px) { usleep(500 * 1000); return; }
    snprintf(tail, sizeof(tail), "/photos/%lld", (long long)id);
    int st = fetch(u, tail, (char *)px, cap, &len);
    pthread_mutex_lock(&lock);
    if (st == 200 && len == NEWS_PHOTO_SIZE) {
        int i = 0;
        while (i < NEWS_WANTED - 1 && slot[i].px && is_wanted(slot[i].id)) i++;
        free(slot[i].px);
        slot[i].px = px;
        slot[i].id = id;
        px = NULL;
    } else {
        refused[refused_n].id = id;
        refused[refused_n].until = st == 404 ? 0 : uptime() + PHOTO_RETRY_S;
        refused_n = (refused_n + 1) % REFUSED;
    }
    pthread_mutex_unlock(&lock);
    free(px);
}

/* Đổi server: bỏ hết tin và ảnh của server cũ */
static void forget(news_state_t s)
{
    pthread_mutex_lock(&lock);
    data.count = 0;
    state = s;
    memset(refused, 0, sizeof(refused));
    for (int i = 0; i < NEWS_WANTED; i++) { free(slot[i].px); slot[i].px = NULL; }
    version++;
    pthread_mutex_unlock(&lock);
}

static void *worker(void *unused)
{
    (void)unused;
    char *reply = malloc(REPLY_MAX);
    double next = 0;
    url_t u = { 0 }, now;
    while (reply) {
        memset(&now, 0, sizeof(now));
        if (!news_url(&now)) memset(&now, 0, sizeof(now));
        if (strcmp(now.host, u.host) || now.port != u.port || strcmp(now.path, u.path)) {
            u = now;
            next = 0;
            forget(u.host[0] ? NEWS_LOADING : NEWS_OFF);
        }
        pthread_mutex_lock(&lock);
        if (again) { again = false; next = 0; }
        pthread_mutex_unlock(&lock);
        int64_t photo;
        if (!u.host[0]) sleep(1);
        else if (uptime() >= next) next = uptime() + (get_news(&u, reply) ? REFRESH_S : RETRY_S);
        else if ((photo = next_photo())) get_photo(&u, photo);
        else usleep(200 * 1000);
    }
    return NULL;
}

void news_start(void)
{
    pthread_t t;
    if (!demo && pthread_create(&t, NULL, worker, NULL) == 0) pthread_detach(t);
}

void news_retry(void)
{
    pthread_mutex_lock(&lock);
    if (!demo) { again = true; if (state == NEWS_FAILED && !data.count) { state = NEWS_LOADING; version++; } }
    pthread_mutex_unlock(&lock);
}

uint32_t news_version(void)
{
    pthread_mutex_lock(&lock);
    uint32_t v = version;
    pthread_mutex_unlock(&lock);
    return v;
}

news_state_t news_get(news_t *out, char *why, size_t cap)
{
    pthread_mutex_lock(&lock);
    news_state_t s = state;
    if (out) *out = data;
    if (why) snprintf(why, cap, "%s", reason);
    pthread_mutex_unlock(&lock);
    return s;
}

void news_want(const int64_t *ids, int n)
{
    pthread_mutex_lock(&lock);
    for (int i = 0; i < NEWS_WANTED; i++) wanted[i] = i < n ? ids[i] : 0;
    pthread_mutex_unlock(&lock);
}

photo_state_t news_photo(int64_t id, uint8_t *out)
{
    pthread_mutex_lock(&lock);
    int i = find_slot(id);
    photo_state_t s = i >= 0 || (demo && slot[0].px) ? PHOTO_READY : is_refused(id) || demo ? PHOTO_NONE : PHOTO_WAIT;
    if (s == PHOTO_READY) memcpy(out, slot[demo ? 0 : i].px, NEWS_PHOTO_SIZE);
    pthread_mutex_unlock(&lock);
    return s;
}

void news_demo(const news_t *n, const uint8_t *photo)
{
    pthread_mutex_lock(&lock);
    demo = true;
    data = *n;
    state = NEWS_READY;
    if (photo && (slot[0].px = malloc(NEWS_PHOTO_SIZE))) memcpy(slot[0].px, photo, NEWS_PHOTO_SIZE);
    version++;
    pthread_mutex_unlock(&lock);
}
