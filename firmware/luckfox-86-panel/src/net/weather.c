#include "weather.h"
#include "cJSON.h"
#include "http.h"
#include "lang.h"
#include "log.h"
#include "storage.h"
#include <math.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#define WET 30                                /* dưới mức này coi như không mưa, dù mã thời tiết là mưa */
#define REFRESH_S (30 * 60)
#define RETRY_S 30
#define REPLY_MAX (48 * 1024)

/* Mã thời tiết WMO */
static wx_kind_t kind_of(int code, int chance)
{
    if (code <= 1) return WX_CLEAR;
    if (code == 2) return WX_PARTLY;
    if (code == 45 || code == 48) return WX_FOG;
    if (code < 51 || chance < WET) return WX_CLOUDY;
    if ((code >= 71 && code <= 77) || code == 85 || code == 86) return WX_SNOW;
    if (code >= 95) return WX_STORM;
    return code == 63 || code == 65 || code == 81 || code == 82 ? WX_HEAVY : WX_DRIZZLE;
}

static double num(const cJSON *o, const char *name, int i)
{
    const cJSON *v = cJSON_GetArrayItem(cJSON_GetObjectItem(o, name), i);
    return cJSON_IsNumber(v) ? v->valuedouble : NAN;
}

static int whole(double v) { return isnan(v) ? 0 : (int)lround(v); }

int weather_parse(const char *json, wx_t *w)
{
    cJSON *root = cJSON_Parse(json);
    const cJSON *h = cJSON_GetObjectItem(root, "hourly"), *d = cJSON_GetObjectItem(root, "daily"), *off = cJSON_GetObjectItem(root, "utc_offset_seconds");
    double start = num(h, "time", 0);
    memset(w, 0, sizeof(*w));
    if (isnan(start) || !cJSON_IsNumber(off)) { cJSON_Delete(root); return -1; }
    w->start = (time_t)start;
    w->offset = off->valueint;
    for (int i = 0; i < WX_HOURS && !isnan(num(h, "temperature_2m", i)); i++, w->hours++) {
        wx_hour_t *o = &w->hour[i];
        o->temp = whole(num(h, "temperature_2m", i));
        o->feels = whole(num(h, "apparent_temperature", i));
        o->humidity = whole(num(h, "relative_humidity_2m", i));
        o->wind = whole(num(h, "wind_speed_10m", i));
        o->chance = whole(num(h, "precipitation_probability", i));
        o->kind = kind_of(whole(num(h, "weather_code", i)), o->chance);
    }
    for (int i = 0; i < WX_DAYS && !isnan(num(d, "temperature_2m_max", i)); i++, w->days++) {
        wx_day_t *o = &w->day[i];
        o->high = whole(num(d, "temperature_2m_max", i));
        o->low = whole(num(d, "temperature_2m_min", i));
        o->kind = kind_of(whole(num(d, "weather_code", i)), whole(num(d, "precipitation_probability_max", i)));
        double up = num(d, "sunrise", i), down = num(d, "sunset", i);
        o->sunrise = isnan(up) ? 0 : (time_t)up;
        o->sunset = isnan(down) ? 0 : (time_t)down;
    }
    cJSON_Delete(root);
    return w->hours >= 24 && w->days ? 0 : -1;
}

static void copy_str(const cJSON *o, const char *name, char *out, size_t cap)
{
    const cJSON *v = cJSON_GetObjectItem(o, name);
    snprintf(out, cap, "%s", cJSON_IsString(v) ? v->valuestring : "");
}

int places_parse(const char *json, place_t out[WX_FOUND])
{
    cJSON *root = cJSON_Parse(json);
    if (!cJSON_IsObject(root)) { cJSON_Delete(root); return -1; }
    int n = 0;
    const cJSON *r;
    cJSON_ArrayForEach(r, cJSON_GetObjectItem(root, "results")) {     /* không tìm thấy: thiếu hẳn "results" */
        const cJSON *lat = cJSON_GetObjectItem(r, "latitude"), *lon = cJSON_GetObjectItem(r, "longitude");
        char region[64], country[64];
        if (n == WX_FOUND) break;
        copy_str(r, "name", out[n].name, sizeof(out[n].name));
        if (!cJSON_IsNumber(lat) || !cJSON_IsNumber(lon) || !out[n].name[0]) continue;
        out[n].lat = lat->valuedouble;
        out[n].lon = lon->valuedouble;
        copy_str(r, "admin1", region, sizeof(region));
        copy_str(r, "country", country, sizeof(country));
        snprintf(out[n].area, sizeof(out[n].area), "%s%s%s", region, region[0] && country[0] ? ", " : "", country);
        n++;
    }
    cJSON_Delete(root);
    return n;
}

int weather_hour(const wx_t *w, time_t now)
{
    if (now < w->start) return -1;
    long i = (long)(now - w->start) / 3600;
    return i + 24 <= w->hours && i / 24 < w->days ? (int)i : -1;
}

const char *weather_name(wx_kind_t k, bool night)
{
    static const char *const NAME[] = { "Trời nắng", "Có mây", "Nhiều mây", "Sương mù", "Có tuyết", "Mưa nhỏ", "Mưa to", "Có dông" };
    return k == WX_CLEAR && night ? tr("Trời quang") : tr(NAME[k]);
}

void weather_summary(const wx_t *w, int from, bool night, char *out, size_t cap)
{
    const char *now = weather_name(w->hour[from].kind, night);
    const char *rain = w->hour[from].kind == WX_DRIZZLE || w->hour[from].kind == WX_HEAVY ? now : tr("Mưa");      /* "Mưa nhỏ đến 05:00", không lặp hai lần */
    char lead[48] = "";
    if (rain != now) snprintf(lead, sizeof(lead), "%s. ", now);
    int a = 0, b;
    while (a < 24 && w->hour[from + a].kind < WX_DRIZZLE) a++;
    if (a == 24) { snprintf(out, cap, tr("%s24 giờ tới không mưa"), lead); return; }
    b = a;
    for (int i = a + 1; i < 24 && i <= b + 3; i++) if (w->hour[from + i].kind >= WX_DRIZZLE) b = i;      /* tạnh 1-2 giờ thì vẫn là một đợt */
    int first = (from + a) % 24, last = (from + b + 1) % 24;
    if (!a && b == 23) snprintf(out, cap, tr("%s%s suốt 24 giờ tới"), lead, rain);
    else if (!a) snprintf(out, cap, tr("%s%s đến %02d:00"), lead, rain, last);
    else if (b == 23) snprintf(out, cap, tr("%s%s từ %02d:00"), lead, rain, first);
    else snprintf(out, cap, tr("%s%s từ %02d:00 đến %02d:00"), lead, rain, first, last);
}

/* ---- luồng nền ---- */

static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
static place_t place, found[WX_FOUND];
static char query[64];
static wx_t data;
static wx_state_t state;
static int found_n, searches;
static bool have_place, have_data, stale, searching;                  /* stale: nơi vừa đổi, lấy lại ngay */
static double fetched;
static uint32_t version;

static double uptime(void)                    /* không nhảy khi giờ được chỉnh qua mạng */
{
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (double)t.tv_sec + (double)t.tv_nsec / 1e9;
}

static int fetch(const char *host, const char *path, char *out)
{
    int port = 80;
    char name[128];
    const char *test = getenv("VELA_METEO");  /* "máy:cổng", để thử không cần mạng */
    snprintf(name, sizeof(name), "%s", test ? test : host);
    char *colon = strchr(name, ':');
    if (colon) { *colon = 0; port = atoi(colon + 1); }
    return http_get(name, port, path, out, REPLY_MAX, 10000) == 200 ? 0 : -1;
}

static void get_weather(char *reply)
{
    static wx_t next;                         /* chỉ luồng nền dùng */
    char path[512];
    pthread_mutex_lock(&lock);
    place_t p = place;
    stale = false;
    pthread_mutex_unlock(&lock);
    snprintf(path, sizeof(path), "/v1/forecast?latitude=%.2f&longitude=%.2f&timezone=auto&timeformat=unixtime&forecast_days=%d"
             "&hourly=temperature_2m,apparent_temperature,relative_humidity_2m,wind_speed_10m,precipitation_probability,weather_code"
             "&daily=temperature_2m_max,temperature_2m_min,weather_code,precipitation_probability_max,sunrise,sunset", p.lat, p.lon, WX_DAYS);
    bool ok = !fetch("api.open-meteo.com", path, reply) && !weather_parse(reply, &next);
    if (!ok) log_line("thời tiết: chưa lấy được dự báo");
    pthread_mutex_lock(&lock);
    if (!stale) {                             /* nơi đổi trong lúc đang lấy: bỏ kết quả này */
        state = ok ? WX_READY : WX_FAILED;
        if (ok) { data = next; have_data = true; fetched = uptime(); }
        version++;
    }
    pthread_mutex_unlock(&lock);
}

static void find_places(char *reply)
{
    char path[320], asked[sizeof(query)];
    place_t got[WX_FOUND];
    size_t n = (size_t)snprintf(path, sizeof(path), "/v1/search?language=%s&count=5&name=", lang_get() == LANG_EN ? "en" : "vi");
    pthread_mutex_lock(&lock);
    memcpy(asked, query, sizeof(asked));
    pthread_mutex_unlock(&lock);
    for (const unsigned char *c = (unsigned char *)asked; *c; c++) n += (size_t)snprintf(path + n, sizeof(path) - n, "%%%02X", *c);
    int count = fetch("geocoding-api.open-meteo.com", path, reply) ? -1 : places_parse(reply, got);
    pthread_mutex_lock(&lock);
    if (!strcmp(asked, query)) {              /* đã hỏi tên khác thì tìm lại */
        searching = false;
        found_n = count < 0 ? -2 : count;
        if (count > 0) memcpy(found, got, sizeof(found));
        version++;
    }
    pthread_mutex_unlock(&lock);
}

static void *worker(void *unused)
{
    (void)unused;
    char *reply = malloc(REPLY_MAX);
    double tried = 0;
    while (reply) {
        pthread_mutex_lock(&lock);
        bool find = searching, get = have_place && (stale || uptime() - tried >= (state == WX_READY ? REFRESH_S : RETRY_S));
        pthread_mutex_unlock(&lock);
        if (find) find_places(reply);
        else if (get) { get_weather(reply); tried = uptime(); }
        else usleep(200 * 1000);
    }
    return NULL;
}

void weather_start(void)
{
    char s[160];
    int used = 0;
    store_get_str("place", s, sizeof(s));
    have_place = stale = sscanf(s, "%lf %lf %n", &place.lat, &place.lon, &used) == 2 && used && s[used];
    if (have_place) snprintf(place.name, sizeof(place.name), "%s", s + used);
    pthread_t t;
    if (pthread_create(&t, NULL, worker, NULL) == 0) pthread_detach(t);
}

bool weather_place(char *name, size_t cap)
{
    pthread_mutex_lock(&lock);
    bool ok = have_place;
    snprintf(name, cap, "%s", ok ? place.name : "");
    pthread_mutex_unlock(&lock);
    return ok;
}

void weather_set_place(const place_t *p)
{
    static pthread_mutex_t one = PTHREAD_MUTEX_INITIALIZER;      /* panel và trang web cùng đổi: nơi trong file phải là nơi đang dùng */
    char s[160];
    pthread_mutex_lock(&one);
    pthread_mutex_lock(&lock);
    place = *p;
    have_place = stale = true;
    have_data = false;
    state = WX_LOADING;
    version++;
    pthread_mutex_unlock(&lock);
    snprintf(s, sizeof(s), "%.4f %.4f %s", p->lat, p->lon, p->name);
    store_set_str("place", s);
    pthread_mutex_unlock(&one);
}

uint32_t weather_version(void)
{
    pthread_mutex_lock(&lock);
    uint32_t v = version;
    pthread_mutex_unlock(&lock);
    return v;
}

wx_state_t weather_get(wx_t *out, int *age_s)
{
    pthread_mutex_lock(&lock);
    wx_state_t s = state;
    *age_s = have_data ? (int)(uptime() - fetched) : -1;
    if (have_data) *out = data;
    pthread_mutex_unlock(&lock);
    return s;
}

int weather_search(const char *name)
{
    pthread_mutex_lock(&lock);
    snprintf(query, sizeof(query), "%s", name);
    searching = true;
    version++;
    int n = ++searches;
    pthread_mutex_unlock(&lock);
    return n;
}

int weather_found(int search, place_t out[WX_FOUND])
{
    pthread_mutex_lock(&lock);
    int n = search != searches ? -3 : searching ? -1 : found_n;
    if (n > 0) memcpy(out, found, sizeof(found));
    pthread_mutex_unlock(&lock);
    return n;
}
