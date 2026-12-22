/* Nối nhạc với giao diện: chép trạng thái trình phát (player.h) vào home_data, chuyển lệnh từ các nút, vẽ nhãn đĩa. Ở chế độ demo thì dùng demo.c */
#include "demo.h"
#include "disc.h"
#include "home_data.h"
#include "player.h"
#include "protocol.h"
#include "screens.h"
#include <string.h>

/* Nền và nhãn đĩa, chọn theo id bài nên mỗi bài luôn một màu */
static const struct { uint32_t color, accent; } LOOK[] = { { 0xc23a3f, 0xffc15a }, { 0x1c6b80, 0xf2e3c4 }, { 0x6a3f9c, 0xff8d5c }, { 0x23785d, 0xffd65e } };

#define SIDE PLAYER_COVER
#define TURN_MS 12000                         /* một vòng đĩa */
#define FRAME_MS 40                           /* hai khung của tấm nền */

static int at;
static uint32_t pic[SIDE * SIDE];             /* ảnh trên nhãn đĩa */
static unsigned pics;                         /* tăng mỗi lần đổi ảnh */
static uint32_t pic_color, turn, turned_at;   /* turn: ms trong vòng */

int music_played(void)
{
    if (!demo_on()) return at;
    return (int)((home_data.music.paused ? home_data.music.paused : time(NULL)) - home_data.music.start);
}

/* Demo chỉ có giây; phần lẻ tính tiếp từ lúc giây đó đổi */
static int demo_ms(void)
{
    static int second = -1;
    static uint32_t second_at;
    int s = music_played();
    if (s != second) { second = s; second_at = lv_tick_get(); }
    if (home_data.music.paused) second_at = lv_tick_get();
    return s * 1000 + (int)LV_MIN(lv_tick_elaps(second_at), 999);
}

int music_played_ms(void)
{
    static int last;
    int ms = demo_on() ? demo_ms() : player_ms();
    if (ms >= last || last - ms > 300) last = ms;        /* trình phát chỉnh lại vị trí mỗi giây: lùi một chút thì đứng chờ */
    return last;
}

/* ---- nhãn đĩa ---- */

/* Bài mới: hai màu của bài cho tới khi có bìa */
static void plain_label(void)
{
    pic_color = home_data.music.color;
    disc_render(pic, SIDE, SIDE, SIDE / 2, SIDE / 2, SIDE, pic_color, home_data.music.accent, 0);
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
    if (demo_on() && pic_color != home_data.music.color) plain_label();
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
    if (demo_on() ? !home_data.music.paused : player_busy()) turn = (turn + LV_MIN(passed, 200)) % TURN_MS;
    if (l->turn != turn || l->pics != pics || (demo_on() && pic_color != home_data.music.color)) music_label_draw(img);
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

static void copy(char *out, size_t cap, const char *s)
{
    out[0] = 0;
    utf8_append(out, cap, s);
}

void music_sync(void)
{
    if (demo_on()) return;
    static char id[sizeof(((track_t *)0)->id)] = "-";     /* khác mọi id, kể cả rỗng */
    static unsigned cover;
    player_t p;
    unsigned k = 0;
    player_get(&p);
    for (const char *c = p.track.id; *c; c++) k = k * 31 + (unsigned char)*c;
    k %= sizeof(LOOK) / sizeof(*LOOK);
    at = p.at;
    home_data.music.on = p.on;
    home_data.music.paused = p.paused;
    home_data.music.shuffle = p.shuffle;
    home_data.music.repeat = p.repeat;
    home_data.music.length = p.track.seconds;
    home_data.music.color = LOOK[k].color;
    home_data.music.accent = LOOK[k].accent;
    copy(home_data.music.title, sizeof(home_data.music.title), p.track.title);
    copy(home_data.music.artist, sizeof(home_data.music.artist), p.error[0] ? p.error : p.track.artist);
    if (strcmp(id, p.track.id)) {
        strcpy(id, p.track.id);
        plain_label();
        cover = 0;
    }
    if (player_cover(pic, &cover)) pics++;
}

void music_command(music_cmd_t cmd, int sec)
{
    if (demo_on()) { demo_music(cmd, sec); return; }
    switch (cmd) {
    case MUSIC_PAUSE: player_pause(!home_data.music.paused); break;
    case MUSIC_NEXT: player_skip(1); break;
    case MUSIC_PREV: player_skip(-1); break;
    case MUSIC_SHUFFLE: player_shuffle(!home_data.music.shuffle); break;
    case MUSIC_REPEAT: player_repeat(!home_data.music.repeat); break;
    case MUSIC_SEEK: player_seek(sec); break;
    }
    music_sync();
}

void music_seek_ms(int ms)
{
    if (demo_on()) { demo_music(MUSIC_SEEK, (ms + 999) / 1000); return; }
    player_seek_ms(ms);
    music_sync();
}

void music_open(void) { screen_open(home_data.music.on ? &screen_music : &screen_explore); }

static void tick(lv_timer_t *t)
{
    (void)t;
    if (demo_on()) return;
    music_sync();
    library_tick();
}

void music_init(void) { lv_timer_create(tick, 100, NULL); }
