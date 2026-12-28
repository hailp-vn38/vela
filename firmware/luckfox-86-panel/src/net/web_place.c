/* Nơi xem thời tiết trên trang web: POST /api/places {"name"} tìm theo tên, PUT /api/place {"name", "lat", "lon"} chọn */
#include "cJSON.h"
#include "weather.h"
#include "web_http.h"
#include <pthread.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#define WAIT_MS 22000                         /* luồng thời tiết có thể đang lấy dự báo: hai lần hỏi Open-Meteo, mỗi lần tối đa 10 giây */

static int bad(struct mg_connection *c) { return web_reply_json(c, 400, "", "{\"error\":\"bad_request\"}"); }

static bool good_name(const char *s)
{
    if (!s || strlen(s) >= sizeof(((place_t *)0)->name) || !s[strspn(s, " ")]) return false;
    for (; *s; s++) if ((unsigned char)*s < ' ') return false;
    return true;
}

static int search(struct mg_connection *c, const cJSON *o)
{
    static pthread_mutex_t one = PTHREAD_MUTEX_INITIALIZER;      /* mỗi lần tìm giữ một luồng web, nên chỉ một lần một lúc */
    const char *name = cJSON_GetStringValue(cJSON_GetObjectItemCaseSensitive(o, "name"));
    place_t found[WX_FOUND];
    int n = -1;
    if (!good_name(name)) return bad(c);
    if (pthread_mutex_trylock(&one)) return web_reply_json(c, 503, "", "{\"error\":\"busy\"}");
    int id = weather_search(name);
    for (int ms = 0; ms < WAIT_MS && (n = weather_found(id, found)) == -1; ms += 100) usleep(100 * 1000);
    pthread_mutex_unlock(&one);
    if (n == -3) return web_reply_json(c, 503, "", "{\"error\":\"busy\"}");
    if (n < 0) return web_reply_json(c, 502, "", "{\"error\":\"offline\"}");
    cJSON *out = cJSON_CreateObject(), *list = cJSON_AddArrayToObject(out, "places");
    for (int i = 0; i < n; i++) {
        cJSON *p = cJSON_CreateObject();
        cJSON_AddStringToObject(p, "name", found[i].name);
        cJSON_AddStringToObject(p, "area", found[i].area);
        cJSON_AddNumberToObject(p, "lat", found[i].lat);
        cJSON_AddNumberToObject(p, "lon", found[i].lon);
        cJSON_AddItemToArray(list, p);
    }
    char *s = cJSON_PrintUnformatted(out);
    int code = web_reply_json(c, 200, "", s);
    free(s);
    cJSON_Delete(out);
    return code;
}

static int choose(struct mg_connection *c, const cJSON *o)
{
    const char *name = cJSON_GetStringValue(cJSON_GetObjectItemCaseSensitive(o, "name"));
    const cJSON *lat = cJSON_GetObjectItemCaseSensitive(o, "lat"), *lon = cJSON_GetObjectItemCaseSensitive(o, "lon");
    if (!good_name(name) || !cJSON_IsNumber(lat) || !cJSON_IsNumber(lon)) return bad(c);
    place_t p = { .lat = lat->valuedouble, .lon = lon->valuedouble };
    if (!(p.lat >= -90 && p.lat <= 90 && p.lon >= -180 && p.lon <= 180)) return bad(c);
    strcpy(p.name, name);
    weather_set_place(&p);
    return web_reply_json(c, 200, "", "{}");
}

int web_place(struct mg_connection *c, const char *method, const char *uri)
{
    bool find = !strcmp(method, "POST") && !strcmp(uri, "/api/places");
    if (!find && (strcmp(method, "PUT") || strcmp(uri, "/api/place"))) return 0;
    cJSON *o = web_read_json(c);
    int code = find ? search(c, o) : choose(c, o);
    cJSON_Delete(o);
    return code;
}
