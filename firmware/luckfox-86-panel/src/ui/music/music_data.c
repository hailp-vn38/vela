/* Bài đang phát: chép trạng thái của nguồn nhạc mỗi 100 ms, chuyển lệnh từ các nút, vẽ nhãn đĩa */
#include "music_data.h"
#include "disc.h"
#include "library.h"
#include "screens.h"
#include "utf8.h"
#include <string.h>

/* Nền và nhãn đĩa, chọn theo id bài nên mỗi bài luôn một màu */
static const struct { uint32_t color, accent; } LOOK[] = { { 0xc23a3f, 0xffc15a }, { 0x1c6b80, 0xf2e3c4 }, { 0x6a3f9c, 0xff8d5c }, { 0x23785d, 0xffd65e } };

#define SIDE PLAYER_COVER
#define TURN_MS 12000                         /* một vòng đĩa */
#define FRAME_MS 40                           /* hai khung của tấm nền */

static const music_source_t *source;
static music_t now;
static uint32_t pic[SIDE * SIDE];             /* ảnh trên nhãn đĩa */
static unsigned pics;                         /* tăng mỗi lần đổi ảnh */
static uint32_t turn, turned_at;              /* turn: ms trong vòng */

const music_t *music_now(void) { return &now; }

int music_played_ms(void)
{
    static int last;
    int ms = source->ms();
    if (ms >= last || last - ms > 300) last = ms;        /* trình phát chỉnh lại vị trí mỗi giây: lùi một chút thì đứng chờ */
    return last;
}

/* ---- nhãn đĩa ---- */

/* Bài mới: hai màu của bài cho tới khi có bìa */
static void plain_label(void)
{
    disc_render(pic, SIDE, SIDE, SIDE / 2, SIDE / 2, SIDE, now.color, now.accent, 0, false);
    turn = 0;
    pics++;
}

typedef struct { lv_obj_t *img; int cx, cy, r, pct; uint32_t turn; unsigned pics; } label_t;

static void label_free(lv_event_t *e)
{
    lv_timer_t *t = lv_event_get_user_data(e);
    lv_free(lv_timer_get_user_data(t));
    lv_timer_delete(t);
}

void music_label_draw(lv_obj_t *img)
{
    label_t *l = lv_obj_get_user_data(img);
    const lv_image_dsc_t *d = lv_image_get_src(img);
    if (!d || !d->data) return;
    l->turn = turn;
    l->pics = pics;
    disc_label((uint32_t *)d->data, d->header.w, d->header.h, l->cx, l->cy, l->r, pic, SIDE, (float)turn * 6.2831853f / TURN_MS, l->pct);
    lv_area_t a;
    lv_obj_get_coords(img, &a);
    a = (lv_area_t){ a.x1 + l->cx - l->r - 1, a.y1 + l->cy - l->r - 1, a.x1 + l->cx + l->r + 1, a.y1 + l->cy + l->r + 1 };
    lv_obj_invalidate_area(img, &a);
}

static void label_tick(lv_timer_t *t)
{
    label_t *l = lv_timer_get_user_data(t);
    lv_obj_t *img = l->img;
    if (!lv_obj_is_visible(img) || (screensaver_active() && lv_obj_get_screen(img) != lv_layer_top())) return;     /* bị màn chờ che */
    uint32_t passed = lv_tick_elaps(turned_at);
    turned_at = lv_tick_get();
    if (source->sounding()) turn = (turn + LV_MIN(passed, 200)) % TURN_MS;
    if (l->turn != turn || l->pics != pics) music_label_draw(img);
}

void music_label(lv_obj_t *img, int cx, int cy, int r, int pct)
{
    label_t *l = lv_malloc(sizeof(*l));
    *l = (label_t){ .img = img, .cx = cx, .cy = cy, .r = r, .pct = pct };
    lv_obj_set_user_data(img, l);
    lv_timer_t *t = lv_timer_create(label_tick, FRAME_MS, l);
    lv_obj_add_event_cb(img, label_free, LV_EVENT_DELETE, t);
    music_label_draw(img);
}

/* ---- trạng thái và lệnh ---- */

void music_sync(void)
{
    static char id[sizeof(now.id)] = "-";     /* khác mọi id, kể cả rỗng */
    static unsigned cover;
    source->get(&now);
    if (strcmp(id, now.id)) {
        strcpy(id, now.id);
        plain_label();
        cover = 0;
    }
    if (source->cover && source->cover(pic, &cover)) pics++;
}

void music_command(music_cmd_t cmd, int at) { source->command(cmd, at); music_sync(); }
void music_seek_ms(int ms) { source->seek_ms(ms); music_sync(); }
void music_play_list(const track_t *t, int n, int at) { source->play_list(t, n, at); music_sync(); }
bool music_play_query(const char *query) { return source->play_query(query); }
const lyrics_t *lyrics_now(void) { return source->lyrics(); }
bool lyrics_loading(void) { return source->lyrics_loading(); }

void music_open(void) { screen_open(now.on ? &screen_music : &screen_explore); }

static void tick(lv_timer_t *t)
{
    (void)t;
    music_sync();
    library_tick();
}

/* ---- nguồn thật ---- */

static void copy(char *out, size_t cap, const char *s)
{
    out[0] = 0;
    utf8_append(out, cap, s);
}

static void player_now(music_t *m)
{
    player_t p;
    unsigned k = 0;
    player_get(&p);
    for (const char *c = p.track.id; *c; c++) k = k * 31 + (unsigned char)*c;
    k %= sizeof(LOOK) / sizeof(*LOOK);
    *m = (music_t){ .on = p.on, .paused = p.paused, .shuffle = p.shuffle, .repeat = p.repeat,
                    .color = LOOK[k].color, .accent = LOOK[k].accent, .length = p.track.seconds, .at = p.at };
    copy(m->id, sizeof(m->id), p.track.id);
    copy(m->title, sizeof(m->title), p.track.title);
    copy(m->artist, sizeof(m->artist), p.error[0] ? p.error : p.track.artist);
}

static void player_do(music_cmd_t cmd, int at)
{
    switch (cmd) {
    case MUSIC_PAUSE: player_pause(!now.paused); break;
    case MUSIC_NEXT: player_skip(1); break;
    case MUSIC_PREV: player_skip(-1); break;
    case MUSIC_SHUFFLE: player_shuffle(!now.shuffle); break;
    case MUSIC_REPEAT: player_repeat(!now.repeat); break;
    case MUSIC_SEEK: player_seek(at); break;
    }
}

static bool play_query(const char *query) { player_play_query(query); return true; }

static const music_source_t PLAYER = { .get = player_now, .ms = player_ms, .sounding = player_busy, .cover = player_cover, .command = player_do,
                                       .seek_ms = player_seek_ms, .play_list = player_play_list, .play_query = play_query, .lyrics = song_words, .lyrics_loading = song_words_loading };
static const music_source_t *source = &PLAYER;

void music_use(const music_source_t *s) { source = s; }
void music_init(void) { lv_timer_create(tick, 100, NULL); }
