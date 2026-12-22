#include "song_lyrics.h"
#include "cJSON.h"
#include "protocol.h"
#include <pthread.h>
#include <string.h>

static pthread_mutex_t mu = PTHREAD_MUTEX_INITIALIZER;
static song_lyrics_t now;
static unsigned version;                      /* tăng mỗi khi đổi bài hoặc có lời */

static const char *str(const cJSON *o, const char *key)
{
    const char *s = cJSON_GetStringValue(cJSON_GetObjectItemCaseSensitive(o, key));
    return s ? s : "";
}

void song_lyrics_want(const char *id)
{
    pthread_mutex_lock(&mu);
    if (strcmp(now.id, id)) {
        now.id[0] = 0;
        utf8_append(now.id, sizeof(now.id), id);
        now.n = 0;
        now.loading = true;
        version++;
    }
    pthread_mutex_unlock(&mu);
}

void song_lyrics_lost(void)
{
    pthread_mutex_lock(&mu);
    if (now.loading) { now.loading = false; version++; }
    pthread_mutex_unlock(&mu);
}

cJSON *song_lyrics_ask(const track_t *t)
{
    pthread_mutex_lock(&mu);
    bool have = now.n && !strcmp(now.id, t->id);
    pthread_mutex_unlock(&mu);
    if (have) return NULL;
    cJSON *o = cJSON_CreateObject();
    cJSON_AddStringToObject(o, "cmd", "lyrics");
    cJSON_AddStringToObject(o, "id", t->id);
    cJSON_AddStringToObject(o, "title", t->title);
    cJSON_AddStringToObject(o, "artist", t->artist);
    cJSON_AddNumberToObject(o, "seconds", t->seconds);
    return o;
}

void song_lyrics_event(const cJSON *e)
{
    const cJSON *line;
    if (!strcmp(str(e, "event"), "error") && !strncmp(str(e, "message"), "lyrics:", 7)) song_lyrics_lost();
    if (strcmp(str(e, "event"), "lyrics")) return;
    pthread_mutex_lock(&mu);
    if (!strcmp(str(e, "id"), now.id)) {
        now.n = 0;
        now.loading = false;
        now.timed = cJSON_IsTrue(cJSON_GetObjectItemCaseSensitive(e, "timed"));
        cJSON_ArrayForEach(line, cJSON_GetObjectItemCaseSensitive(e, "lines")) {
            if (now.n == SONG_LINES) break;
            const cJSON *at = cJSON_GetObjectItemCaseSensitive(line, "at");
            song_line_t *l = &now.line[now.n++];
            *l = (song_line_t){ .at = cJSON_IsNumber(at) ? at->valueint : 0 };
            utf8_append(l->text, sizeof(l->text), str(line, "text"));
        }
        version++;
    }
    pthread_mutex_unlock(&mu);
}

bool song_lyrics_get(song_lyrics_t *out, unsigned *seen)
{
    pthread_mutex_lock(&mu);
    bool fresh = version != *seen;
    if (fresh) { *out = now; *seen = version; }
    pthread_mutex_unlock(&mu);
    return fresh;
}
