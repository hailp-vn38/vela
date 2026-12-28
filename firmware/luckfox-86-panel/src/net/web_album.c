/* Album trên trang web: GET /api/photos, POST /api/photos (điểm ảnh rồi tới JPEG nhỏ), GET /api/photos/<số>/thumb, DELETE /api/photos/<số>,
 * PUT và DELETE /api/photos/<số>/chosen: chọn, bỏ chọn cho màn chờ */
#include "album.h"
#include "cJSON.h"
#include "web_http.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int list(struct mg_connection *c)
{
    int *ids = malloc(ALBUM_MAX * sizeof(*ids));
    if (!ids) return web_reply_json(c, 503, "", "{\"error\":\"busy\"}");
    cJSON *o = cJSON_CreateObject();
    cJSON_AddNumberToObject(o, "version", album_version());                /* đọc trước danh sách: ảnh đổi giữa chừng thì trang sẽ hỏi lại */
    int n = album_list(ids, ALBUM_MAX), k = 0;
    cJSON_AddItemToObject(o, "photos", cJSON_CreateIntArray(ids, n));
    for (int i = 0; i < n; i++) if (album_chosen(ids[i])) ids[k++] = ids[i];
    cJSON_AddItemToObject(o, "chosen", cJSON_CreateIntArray(ids, k));
    cJSON_AddBoolToObject(o, "full", album_full());
    char *s = cJSON_PrintUnformatted(o);
    int code = web_reply_json(c, 200, "", s);
    free(s);
    cJSON_Delete(o);
    free(ids);
    return code;
}

static int add(struct mg_connection *c)
{
    long long size = mg_get_request_info(c)->content_length, left = size;
    album_upload_t u;
    char buf[8192], out[32];
    if (size <= ALBUM_BYTES || size > ALBUM_BYTES + ALBUM_THUMB_MAX) return web_reply_json(c, 400, "", "{\"error\":\"bad_request\"}");
    if (!album_begin(&u)) return web_reply_json(c, 507, "", "{\"error\":\"full\"}");
    while (left > 0) {
        int n = mg_read(c, buf, left < (long long)sizeof(buf) ? (size_t)left : sizeof(buf));
        if (n <= 0) break;
        album_write(&u, buf, (size_t)n);
        left -= n;
    }
    if (left) u.bad = true;                   /* đứt giữa chừng */
    int id = album_end(&u);
    if (!id) return web_reply_json(c, 500, "", "{\"error\":\"not_saved\"}");
    snprintf(out, sizeof(out), "{\"id\":%d}", id);
    return web_reply_json(c, 200, "", out);
}

static int thumb(struct mg_connection *c, int id)
{
    uint8_t *jpeg = malloc(ALBUM_THUMB_MAX);
    size_t n = jpeg ? album_thumb(id, jpeg, ALBUM_THUMB_MAX) : 0;
    int code = n ? web_reply(c, 200, "image/jpeg", "", jpeg, n) : web_reply_json(c, 404, "", "{\"error\":\"not_found\"}");
    free(jpeg);
    return code;
}

int web_album(struct mg_connection *c, const char *method, const char *path)
{
    int id = 0, used = 0;
    bool get = !strcmp(method, "GET");
    if (!path[0]) return get ? list(c) : !strcmp(method, "POST") ? add(c) : 0;
    if (sscanf(path, "/%9d%n", &id, &used) != 1 || id <= 0) return 0;
    if (get && !strcmp(path + used, "/thumb")) return thumb(c, id);
    bool drop = !strcmp(method, "DELETE"), chosen = !strcmp(path + used, "/chosen");
    if ((drop && !path[used]) || (chosen && (drop || !strcmp(method, "PUT"))))
        return (chosen ? album_choose(id, !drop) : album_remove(id)) ? web_reply_json(c, 200, "", "{}") : web_reply_json(c, 404, "", "{\"error\":\"not_found\"}");
    return 0;
}
