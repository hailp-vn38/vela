#include "library.h"
#include "demo.h"
#include "home_data.h"
#include "music_catalog.h"
#include "screens.h"
#include <string.h>

/* ---- dữ liệu mẫu ---- */

const song_t library_song[] = {
    { "Đêm trên vịnh", "Sóng Đêm", 0xc23a3f, 0xffc15a, 256 },
    { "Phố sau mưa", "Hiên Nhà", 0x235f96, 0x8fd3ff, 221 },
    { "Chuyến tàu cuối", "Mây Lang Thang", 0x5d3a86, 0xa78bff, 305 },
    { "Ngủ quên trên đồi", "Hiên Nhà", 0x1f6e5a, 0x7fe0b8, 198 },
    { "Bài hát viết cho những ngày chưa về", "Người Gác Đèn", 0xa8452f, 0xffc15a, 274 },
    { "Mùa gió", "Sóng Đêm", 0x235f96, 0xfff3e2, 233 },
    { "Tách trà nguội", "Mây Lang Thang", 0x93401f, 0xff8d5c, 187 },
    { "Hải đăng", "Người Gác Đèn", 0x8f2730, 0x8fd3ff, 242 },
    { "Tiếng ve", "Hiên Nhà", 0x1f6e5a, 0xffe8a8, 209 },
    { "Ngày mai trời nắng", "Sóng Đêm", 0xa8452f, 0xffe8a8, 215 },
};

static const uint8_t ALL[] = { 0, 1, 2, 3, 4, 5, 6, 7, 8, 9 };
static const uint8_t SONG_DEM[] = { 0, 5, 9 }, HIEN_NHA[] = { 1, 3, 8 }, LANG_THANG[] = { 2, 6 }, GAC_DEN[] = { 4, 7 };

#define LIST(name, sub, color, cover) { ALBUM_LIST, name, sub ", 10 bài", color, 0xfff3e2, cover, ALL, 10 }
#define RAIN   LIST("Chiều mưa ở nhà", "Gợi ý cho hôm nay", 0x235f96, 1)
#define NIGHT  LIST("Đêm trên vịnh", "Sóng Đêm", 0x4b3a9c, 2)
#define SUNSET LIST("Hoàng hôn", "Acoustic", 0x8f2730, 5)
static const album_t PICKS[] = {
    RAIN, NIGHT, LIST("Cà phê sáng", "Nhẹ nhàng, không lời", 0xa8452f, 3), LIST("Lên núi", "Nhạc đi đường", 0x1f6e5a, 4), SUNSET,
    LIST("Chạy bộ", "Nhịp nhanh", 0x5d3a86, 6), LIST("Lửa trại", "Hát cùng nhau", 0x93401f, 7),
};
#define RANK(n, name, artist, color, accent) { ALBUM_SONG, name, artist, color, accent, n }
static const album_t CHART[] = {
    RANK(1, "Đêm trên vịnh", "Sóng Đêm", 0xc23a3f, 0xffc15a), RANK(2, "Phố sau mưa", "Hiên Nhà", 0x235f96, 0x8fd3ff),
    RANK(3, "Chuyến tàu cuối", "Mây Lang Thang", 0x5d3a86, 0xa78bff), RANK(4, "Ngủ quên trên đồi", "Hiên Nhà", 0x1f6e5a, 0x7fe0b8),
    RANK(5, "Bài hát viết cho những ngày chưa về", "Người Gác Đèn", 0xa8452f, 0xffc15a), RANK(6, "Mùa gió", "Sóng Đêm", 0x235f96, 0xfff3e2),
    RANK(7, "Tách trà nguội", "Mây Lang Thang", 0x93401f, 0xff8d5c), RANK(8, "Hải đăng", "Người Gác Đèn", 0x8f2730, 0x8fd3ff),
    RANK(9, "Tiếng ve", "Hiên Nhà", 0x1f6e5a, 0xffe8a8), RANK(10, "Ngày mai trời nắng", "Sóng Đêm", 0xa8452f, 0xffe8a8),
};
static const album_t ARTISTS[] = {
    { ALBUM_ARTIST, "Sóng Đêm", "Nghệ sĩ, 3 bài", 0xc23a3f, 0xffc15a, 0, SONG_DEM, 3 }, { ALBUM_ARTIST, "Hiên Nhà", "Nghệ sĩ, 3 bài", 0x1f6e5a, 0x7fe0b8, 0, HIEN_NHA, 3 },
    { ALBUM_ARTIST, "Mây Lang Thang", "Nghệ sĩ, 2 bài", 0x5d3a86, 0xa78bff, 0, LANG_THANG, 2 }, { ALBUM_ARTIST, "Người Gác Đèn", "Nghệ sĩ, 2 bài", 0x235f96, 0x8fd3ff, 0, GAC_DEN, 2 },
};
static const album_t HEARD[] = { SUNSET, NIGHT, RAIN };

album_t library_chart = LIST("Thịnh hành", "Nghe nhiều nhất", 0x5d3a86, 6);
const album_t *const library_first = &PICKS[1];
shelf_t library_shelf[SHELVES] = { { "Gợi ý", PICKS, 7 }, { "Thịnh hành", CHART, 10 }, { "Nghệ sĩ", ARTISTS, 4 }, { "Đã nghe", HEARD, 3 } };

/* ---- kho thật ---- */

#define RETRY_MS 30000
#define STALE_MS (6 * 3600 * 1000)

/* Bản sao riêng của một danh sách: kệ có tải lại thì màn đang mở và nhạc đang phát không đổi theo */
typedef struct { album_t a; card_t card; track_t track[CATALOG_TRACKS]; int count; } opened_t;

static catalog_t cat;
static unsigned version;
static uint32_t loaded_at;
static album_t picks[CATALOG_SHELF], chart[CATALOG_SHELF], artists[CATALOG_SHELF];
static opened_t opened, playing;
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
    if (demo_on()) return LIBRARY_READY;
    catalog_state_t s = catalog_state();
    return s == CATALOG_FAILED ? LIBRARY_FAILED : s == CATALOG_READY ? LIBRARY_READY : LIBRARY_LOADING;
}

library_state_t library_state(void)
{
    if (demo_on() || version) return LIBRARY_READY;
    return catalog_state() == CATALOG_FAILED ? LIBRARY_FAILED : LIBRARY_LOADING;
}

unsigned library_version(void) { return version; }

void library_load(void)
{
    if (demo_on()) return;
    loaded_at = lv_tick_get();
    catalog_load();
}

static void start(int at)
{
    want = -1;
    playing = opened;
    playing.a = album_of(&playing.card, playing.a.kind, playing.track, playing.count);
    player_play_list(playing.track, playing.count, at);
    music_sync();
}

void library_tick(void)
{
    if (demo_on()) return;
    if (!loaded_at) {                         /* lúc khởi động */
        for (int i = 0; i < SHELVES; i++) library_shelf[i].count = 0;      /* bỏ dữ liệu mẫu */
        library_load();
    }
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
    if (demo_on() || a == &opened.a) return a;
    want = -1;
    if (a == &playing.a) opened = playing;
    else {
        opened.a.kind = a->kind;
        opened.card = (card_t){ .color = a->color };
        lv_strlcpy(opened.card.title, a->name, sizeof(opened.card.title));
        lv_strlcpy(opened.card.sub, a->sub, sizeof(opened.card.sub));
        lv_strlcpy(opened.card.art, a->art, sizeof(opened.card.art));
        lv_strlcpy(opened.card.kind, a->type, sizeof(opened.card.kind));
        lv_strlcpy(opened.card.id, a->id, sizeof(opened.card.id));
        opened.count = a->tracks ? a->count : -1;
        if (a->tracks) memcpy(opened.track, a->tracks, sizeof(*a->tracks) * (size_t)a->count);
        else catalog_open(a->type, a->id);
    }
    opened.a = album_of(&opened.card, opened.a.kind, opened.track, opened.count);
    return &opened.a;
}

int library_count(const album_t *a) { return demo_on() ? a->count : opened.count; }

song_t library_song_at(const album_t *a, int i)
{
    if (demo_on()) return library_song[a->songs[i]];
    const track_t *t = &opened.track[i];
    return (song_t){ .title = t->title, .artist = t->artist, .length = t->seconds };
}

static int find(const opened_t *o)
{
    player_t p;
    player_get(&p);
    if (p.on && p.track.id[0]) for (int i = 0; i < o->count; i++) if (!strcmp(o->track[i].id, p.track.id)) return i;
    return -1;
}

int library_current(const album_t *a)
{
    if (!demo_on()) return find(&opened);
    int at;
    const album_t *l = demo_list(&at);
    return l && l->kind == a->kind && !strcmp(l->name, a->name) ? at : -1;
}

void library_play(const album_t *a, int at)
{
    if (demo_on()) { demo_play_list(a, at); return; }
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
    if (demo_on()) return demo_list(NULL);
    return find(&playing) >= 0 ? &playing.a : NULL;
}
