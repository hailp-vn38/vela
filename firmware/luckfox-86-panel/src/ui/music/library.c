#include "library.h"
#include "music_catalog.h"
#include "music_data.h"
#include "screens.h"
#include <string.h>

album_t library_chart;
shelf_t library_shelf[SHELVES] = { { .name = "Gợi ý" }, { .name = "Thịnh hành" }, { .name = "Nghệ sĩ" }, { .name = "Đã nghe" } };

#define RETRY_MS 30000
#define STALE_MS (6 * 3600 * 1000)

/* Bản sao riêng của một danh sách: kệ có tải lại thì màn đang mở và nhạc đang phát không đổi theo */
typedef struct { album_t a; card_t card; track_t track[CATALOG_TRACKS]; int count; } opened_t;

static catalog_t cat;
static unsigned version;
static uint32_t loaded_at;
static album_t picks[CATALOG_SHELF], chart[CATALOG_SHELF], artists[CATALOG_SHELF];
static opened_t opened, playing;
static bool sample;                           /* kệ là dữ liệu mẫu: không tải gì */
static int want = -1;                         /* tải xong thì phát từ bài này; -1: không phát */

static album_t album_of(const card_t *c, album_kind_t kind, const track_t *tracks, int count)
{
    return (album_t){ .kind = kind, .name = c->title, .sub = c->sub, .color = c->color ? c->color : 0x4b3a9c, .accent = 0xfff3e2,
                      .type = c->kind, .id = c->id, .art = c->art, .tracks = tracks, .count = count };
}

static void fill_shelves(void)
{
    static const uint32_t LOOK[][2] = { { 0xc23a3f, 0xffc15a }, { 0x235f96, 0x8fd3ff }, { 0x5d3a86, 0xa78bff }, { 0x1f6e5a, 0x7fe0b8 }, { 0xa8452f, 0xffc15a } };
    int n = 0, top = cat.chart_n < CATALOG_SHELF ? cat.chart_n : CATALOG_SHELF;
    if (cat.picks_n) picks[n++] = album_of(&cat.picks, ALBUM_LIST, cat.picks_track, cat.picks_n);
    for (int i = 0; i < cat.lists_n && n < CATALOG_SHELF; i++) picks[n++] = album_of(&cat.lists[i], ALBUM_LIST, NULL, 0);
    library_shelf[0] = (shelf_t){ "Gợi ý", picks, n };
    library_chart = album_of(&cat.chart, ALBUM_LIST, cat.chart_track, cat.chart_n);
    for (int i = 0; i < top; i++)
        chart[i] = (album_t){ .kind = ALBUM_SONG, .name = cat.chart_track[i].title, .sub = cat.chart_track[i].artist, .cover = i + 1,
                              .color = LOOK[i % 5][0], .accent = LOOK[i % 5][1] };
    library_shelf[1] = (shelf_t){ "Thịnh hành", chart, top };
    for (int i = 0; i < cat.artists_n; i++) artists[i] = album_of(&cat.artists[i], ALBUM_ARTIST, NULL, 0);
    library_shelf[2] = (shelf_t){ "Nghệ sĩ", artists, cat.artists_n };
    library_shelf[3].count = 0;               /* Đã nghe: chưa ghi lại */
}

library_state_t library_load_state(void)
{
    if (sample) return LIBRARY_READY;
    catalog_state_t s = catalog_state();
    return s == CATALOG_FAILED ? LIBRARY_FAILED : s == CATALOG_READY ? LIBRARY_READY : LIBRARY_LOADING;
}

library_state_t library_state(void)
{
    if (sample || version) return LIBRARY_READY;
    return catalog_state() == CATALOG_FAILED ? LIBRARY_FAILED : LIBRARY_LOADING;
}

unsigned library_version(void) { return version; }

void library_load(void)
{
    if (sample) return;
    loaded_at = lv_tick_get();
    catalog_load();
}

/* Trỏ các chuỗi và danh sách bài của o->a vào bản sao trong o */
static void own(opened_t *o)
{
    o->a.name = o->card.title;
    o->a.sub = o->card.sub;
    o->a.type = o->card.kind;
    o->a.id = o->card.id;
    o->a.art = o->card.art;
    o->a.tracks = o->track;
    o->a.count = o->count;
}

static void start(int at)
{
    want = -1;
    playing = opened;
    own(&playing);
    music_play_list(playing.track, playing.count, at);
}

void library_tick(void)
{
    if (sample) return;
    if (!loaded_at) library_load();           /* lúc khởi động */
    if (catalog_get(&cat, &version)) fill_shelves();
    catalog_state_t s = catalog_state();
    uint32_t age = lv_tick_elaps(loaded_at);
    if ((s == CATALOG_FAILED && age > RETRY_MS) || (s == CATALOG_READY && age > STALE_MS && !screen_is(&screen_explore))) library_load();
    if (opened.count == -1) {
        opened.count = catalog_page(opened.track);
        if (opened.count > 0 && want >= 0) start(want);
    }
}

const album_t *library_open(const album_t *a)
{
    if (a == &opened.a) return a;
    want = -1;
    if (a == &playing.a) opened = playing;
    else {
        opened.a = *a;
        lv_strlcpy(opened.card.title, a->name, sizeof(opened.card.title));
        lv_strlcpy(opened.card.sub, a->sub, sizeof(opened.card.sub));
        lv_strlcpy(opened.card.art, a->art, sizeof(opened.card.art));
        lv_strlcpy(opened.card.kind, a->type, sizeof(opened.card.kind));
        lv_strlcpy(opened.card.id, a->id, sizeof(opened.card.id));
        opened.count = a->tracks ? a->count : -1;
        if (a->tracks) memcpy(opened.track, a->tracks, sizeof(*a->tracks) * (size_t)a->count);
        else catalog_open(a->type, a->id);
    }
    own(&opened);
    return &opened.a;
}

int library_count(const album_t *a) { (void)a; return opened.count; }

const track_t *library_song_at(const album_t *a, int i) { (void)a; return &opened.track[i]; }

static int find(const opened_t *o)
{
    const music_t *m = music_now();
    if (m->on && m->id[0]) for (int i = 0; i < o->count; i++) if (!strcmp(o->track[i].id, m->id)) return i;
    return -1;
}

int library_current(const album_t *a) { (void)a; return find(&opened); }

void library_play(const album_t *a, int at)
{
    library_open(a);
    if (opened.count > 0) start(at);
    else {
        want = at;
        if (opened.count == -2) {             /* lần trước hỏng: thử lại */
            opened.count = -1;
            catalog_open(opened.card.kind, opened.card.id);
        }
    }
}

const album_t *library_playing(void)
{
    return find(&playing) >= 0 ? &playing.a : NULL;
}

void library_demo(const shelf_t shelf[SHELVES], const album_t *ranking)
{
    memcpy(library_shelf, shelf, sizeof(library_shelf));
    library_chart = *ranking;
    sample = true;
}
