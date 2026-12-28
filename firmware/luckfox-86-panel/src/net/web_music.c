/* Tìm bài từ trang web: POST /api/songs {"query"}. Phát bài tìm được là lệnh music_open của /api/action (web_panel.c) */
#include "cJSON.h"
#include "player.h"
#include "web_http.h"
#include <pthread.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#define WAIT_MS 20000                         /* lần đầu còn phải mở music-player */
#define QUERY 128

static bool good_query(const char *s)
{
    if (!s || strlen(s) >= QUERY || !s[strspn(s, " ")]) return false;
    for (; *s; s++) if ((unsigned char)*s < ' ') return false;
    return true;
}

static int search(struct mg_connection *c, const char *query)
{
    static pthread_mutex_t one = PTHREAD_MUTEX_INITIALIZER;      /* mỗi lần tìm giữ một luồng web, nên chỉ một lần một lúc */
    track_t found[PLAYER_FOUND];
    int n = -1;
    if (!good_query(query)) return web_reply_json(c, 400, "", "{\"error\":\"bad_request\"}");
    if (pthread_mutex_trylock(&one)) return web_reply_json(c, 503, "", "{\"error\":\"busy\"}");
    player_search(FIND_WEB, query);
    for (int ms = 0; ms < WAIT_MS && (n = player_found(FIND_WEB, found)) == -1; ms += 100) usleep(100 * 1000);
    pthread_mutex_unlock(&one);
    if (n < 0) return web_reply_json(c, 502, "", "{\"error\":\"offline\"}");
    cJSON *out = cJSON_CreateObject(), *list = cJSON_AddArrayToObject(out, "songs");
    for (int i = 0; i < n; i++) {
        cJSON *s = cJSON_CreateObject();
        cJSON_AddStringToObject(s, "id", found[i].id);
        cJSON_AddStringToObject(s, "title", found[i].title);
        cJSON_AddStringToObject(s, "artist", found[i].artist);
        cJSON_AddNumberToObject(s, "seconds", found[i].seconds);
        cJSON_AddItemToArray(list, s);
    }
    char *s = cJSON_PrintUnformatted(out);
    int code = web_reply_json(c, 200, "", s);
    free(s);
    cJSON_Delete(out);
    return code;
}

int web_music(struct mg_connection *c)
{
    cJSON *o = web_read_json(c);
    int code = search(c, cJSON_GetStringValue(cJSON_GetObjectItemCaseSensitive(o, "query")));
    cJSON_Delete(o);
    return code;
}
