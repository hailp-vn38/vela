#include "music_catalog.h"
#include "cJSON.h"
#include "log.h"
#include "protocol.h"
#include <pthread.h>
#include <string.h>

static pthread_mutex_t mu = PTHREAD_MUTEX_INITIALIZER;
static catalog_t cat;
static catalog_state_t state = CATALOG_LOADING;
static unsigned version;                      /* tăng mỗi lần có bản mới; 0: chưa có */
static track_t page[CATALOG_TRACKS];
static int pages = -2;
static char page_id[80];

static const char *str(const cJSON *o, const char *key)
{
    const char *s = cJSON_GetStringValue(cJSON_GetObjectItemCaseSensitive(o, key));
    return s ? s : "";
}

static card_t read_card(const cJSON *o)
{
    card_t c = { 0 };
    const cJSON *color = cJSON_GetObjectItemCaseSensitive(o, "color");
    utf8_append(c.kind, sizeof(c.kind), str(o, "kind"));
    utf8_append(c.id, sizeof(c.id), str(o, "id"));
    utf8_append(c.title, sizeof(c.title), str(o, "title"));
    utf8_append(c.sub, sizeof(c.sub), str(o, "subtitle"));
    utf8_append(c.art, sizeof(c.art), str(o, "art"));
    if (cJSON_IsNumber(color)) c.color = (uint32_t)color->valueint;
    return c;
}

static int read_tracks(const cJSON *o, track_t *out)
{
    const cJSON *t;
    int n = 0;
    cJSON_ArrayForEach(t, cJSON_GetObjectItemCaseSensitive(o, "tracks")) if (n < CATALOG_TRACKS) out[n++] = player_track(t);
    return n;
}

static int read_shelf(const cJSON *list, card_t *out)
{
    const cJSON *c;
    int n = 0;
    cJSON_ArrayForEach(c, list) if (n < CATALOG_SHELF) out[n++] = read_card(c);
    return n;
}

static void on_explore(const cJSON *e)
{
    const cJSON *picks = cJSON_GetObjectItemCaseSensitive(e, "picks"), *chart = cJSON_GetObjectItemCaseSensitive(e, "chart");
    cat.picks = read_card(picks);
    cat.chart = read_card(chart);
    cat.picks_n = read_tracks(picks, cat.picks_track);
    cat.chart_n = read_tracks(chart, cat.chart_track);
    cat.lists_n = read_shelf(cJSON_GetObjectItemCaseSensitive(e, "lists"), cat.lists);
    cat.artists_n = read_shelf(cJSON_GetObjectItemCaseSensitive(e, "artists"), cat.artists);
    state = CATALOG_READY;
    version++;
}

void catalog_event(const cJSON *e)
{
    const char *name = str(e, "event"), *why = str(e, "message");
    pthread_mutex_lock(&mu);
    if (!strcmp(name, "explore")) on_explore(e);
    else if (!strcmp(name, "page") && !strcmp(str(e, "id"), page_id)) {
        pages = read_tracks(e, page);
        if (!pages) pages = -2;
    } else if (!strcmp(name, "error") && !strncmp(why, "explore:", 8)) state = CATALOG_FAILED;
    else if (!strcmp(name, "error") && !strncmp(why, "open:", 5) && pages == -1) pages = -2;
    pthread_mutex_unlock(&mu);
}

void catalog_lost(void)
{
    pthread_mutex_lock(&mu);
    if (state == CATALOG_LOADING) state = CATALOG_FAILED;
    if (pages == -1) pages = -2;
    pthread_mutex_unlock(&mu);
}

void catalog_load(void)
{
    pthread_mutex_lock(&mu);
    state = CATALOG_LOADING;
    pthread_mutex_unlock(&mu);
    if (!player_command("explore", NULL, NULL)) catalog_lost();
}

catalog_state_t catalog_state(void)
{
    pthread_mutex_lock(&mu);
    catalog_state_t s = state;
    pthread_mutex_unlock(&mu);
    return s;
}

bool catalog_get(catalog_t *out, unsigned *seen)
{
    pthread_mutex_lock(&mu);
    bool fresh = version != *seen;
    if (fresh) { *out = cat; *seen = version; }
    pthread_mutex_unlock(&mu);
    return fresh;
}

void catalog_open(const char *kind, const char *id)
{
    pthread_mutex_lock(&mu);
    pages = -1;
    page_id[0] = 0;
    utf8_append(page_id, sizeof(page_id), id);
    pthread_mutex_unlock(&mu);
    if (!player_command("open", kind, id)) catalog_lost();
}

int catalog_page(track_t out[CATALOG_TRACKS])
{
    pthread_mutex_lock(&mu);
    if (pages > 0) memcpy(out, page, sizeof(*page) * (size_t)pages);
    int n = pages;
    pthread_mutex_unlock(&mu);
    return n;
}
