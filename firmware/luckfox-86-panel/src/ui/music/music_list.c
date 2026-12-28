/* Danh sách nhạc: phần đầu có bìa và nút phát, bên dưới là các bài. Cuộn thì phần đầu thu lại còn tên. Thiết kế: docs/giao-dien.md */
#include "city.h"
#include "lang.h"
#include "land.h"
#include "music_data.h"
#include "music_parts.h"
#include "screens.h"
#include "widgets.h"

#define HEAD 332
#define BAR 92                                /* phần đầu lúc đã thu lại */
#define ROW 92

static lv_obj_t *root, *page, *view, *name, *play, *play_icon, *play_text, *shuffle, *bars, *bar[4], *mic_btn;
static lv_timer_t *timer;
static const album_t *album;
static bool jump;                             /* mở ra thì cuộn tới bài đang phát */
static int count;                             /* số dòng đang có; -1 đang tải, -2 không tải được */
static int lit;                               /* dòng đang tô sáng; -1: không có */

static lv_obj_t *row_of(int i) { return lv_obj_get_child(view, i + 1); }      /* con đầu tiên là phần đầu */

static lv_color_t lit_ink(void) { return land_on() ? lv_color_hex(land_ink(land(), 1)) : city_on() ? MUSIC_INK : MUSIC_DARK; }

/* Ruộng bậc thang: mỗi dòng một thửa, tự vẽ mép trên của mình; Thành phố: ô kính cho bài đang phát, còn lại chỉ có vạch chia */
static uint32_t field(int i) { return land()->tier[i >= 0 && i == lit ? 1 : 4]; }

static void draw_row(lv_event_t *e)
{
    int i = (int)(intptr_t)lv_event_get_user_data(e);
    lv_layer_t *l = lv_event_get_layer(e);
    lv_area_t a;
    lv_obj_get_coords(lv_event_get_target_obj(e), &a);
    if (city_on()) {
        if (i == lit) city_pane(l, 24, a.y1, 672, ROW, 22, 0xb9a7ff, false);
        else if (i + 1 != lit) city_shade(l, 40, a.y2 - 1, 640, 2, 0xffffff, 19);
        return;
    }
    if (i) land_rect(l, 0, a.y1, 720, LAND_EDGE, 0, field(i - 1));
    land_rect(l, 0, a.y1 + LAND_EDGE, 720, ROW - LAND_EDGE, 0, field(i));
    land_edge(l, 0, a.y1 + LAND_EDGE / 2, i, field(i), land()->bank);
}

static void draw_sky(lv_event_t *e)
{
    lv_layer_t *l = lv_event_get_layer(e);
    if (city_on()) { city_draw(l); return; }
    land_rect(l, 0, 0, 720, 720, 0, land()->sky[0]);
    land_sun(l, land(), 585, 215, 95);
}

static void draw_page(lv_event_t *e)
{
    draw_sky(e);
    int y = HEAD - lv_obj_get_scroll_y(view) + LAND_EDGE / 2;
    if (land_on()) land_tier(lv_event_get_layer(e), land(), y, 0, land()->tier[4]);
}

static void light(int i, bool on)
{
    lv_obj_t *r = row_of(i);
    bool bay = theme_get() == THEME_BAY;
    lv_obj_set_style_bg_opa(r, on && bay ? LV_OPA_COVER : 0, 0);
    lv_obj_set_style_text_color(r, on ? lit_ink() : MUSIC_INK, 0);
    if (!bay) lv_obj_invalidate(view);        /* mép dòng kế cũng đổi màu */
    show(lv_obj_get_child(r, 0), !on);        /* số thứ tự nhường chỗ cho cột nhạc */
}

static void refresh(void)
{
    static const uint8_t H[4][4] = { { 14, 30, 20, 26 }, { 24, 16, 30, 12 }, { 30, 22, 12, 20 }, { 18, 28, 24, 32 } };
    int now = library_current(album);
    bool playing = now >= 0 && !music_now()->paused, mix = now >= 0 && music_now()->shuffle;
    if (now != lit) {
        int old = lit;
        lit = now;
        if (old >= 0) light(old, false);
        if (now >= 0) light(now, true);
        show(bars, now >= 0);
        lv_obj_set_y(bars, HEAD + now * ROW + 29);
    }
    for (int i = 0; i < 4; i++) lv_obj_set_height(bar[i], playing ? H[lv_tick_get() / 200 % 4][i] : 8);
    set_text(play_icon, icon_utf8(playing ? "pause" : "play"));
    set_text(play_text, playing ? tr("Dừng") : tr("Phát"));
    music_pill(shuffle, mix, 0x1a1530, 6);
    show(name, lv_obj_get_scroll_y(view) > HEAD - BAR - 40);
    lv_obj_set_height(view, minibar_update() ? 720 - MINI_H : 720);
}

static void build(void);

static void tick(lv_timer_t *t)
{
    (void)t;
    if (count != library_count(album)) {      /* các bài vừa tải xong */
        lv_obj_delete(page);
        build();
    }
    wake_mic_update(mic_btn);
    refresh();
}

static void back(lv_event_t *e) { (void)e; screen_back(); }
static void scrolled(lv_event_t *e) { (void)e; show(name, lv_obj_get_scroll_y(view) > HEAD - BAR - 40); }

static void press_row(lv_event_t *e)
{
    library_play(album, (int)(intptr_t)lv_event_get_user_data(e));
    refresh();
}

static void press_play(lv_event_t *e)
{
    (void)e;
    if (library_current(album) >= 0) music_command(MUSIC_PAUSE, 0);
    else library_play(album, 0);
    refresh();
}

static void press_shuffle(lv_event_t *e)
{
    (void)e;
    if (library_current(album) >= 0) music_command(MUSIC_SHUFFLE, 0);
    else if (count > 0) {
        if (!music_now()->shuffle) music_command(MUSIC_SHUFFLE, 0);
        library_play(album, (int)lv_rand(0, (uint32_t)count - 1));
    }
    refresh();
}

static lv_obj_t *pill(lv_obj_t *p, int x, int w, lv_event_cb_t cb)
{
    lv_obj_t *b = box(p, w, 68, MUSIC_KEY);
    lv_obj_set_pos(b, x, 246);
    lv_obj_set_style_radius(b, 34, 0);
    lv_obj_set_style_opa(b, LV_OPA_50, LV_STATE_PRESSED);
    lv_obj_add_event_cb(b, cb, LV_EVENT_CLICKED, NULL);
    return b;
}

static void create_head(void)
{
    lv_obj_t *h = box(view, 720, HEAD, lv_color_hex(album->color));
    lv_obj_set_style_radius(h, 0, 0);
    if (theme_get() != THEME_BAY) lv_obj_set_style_bg_opa(h, 0, 0);
    if (album->kind == ALBUM_ARTIST) artist_picture(h, 464, 92, 224, album);
    else {
        disc_picture(h, 416, 98, 204, 0, 70, album->color, album->accent);
        cover_picture(h, 472, 92, album, true);
    }
    const lv_font_t *f = fonts_make(42);      /* tối đa hai dòng, dòng cuối luôn sát dòng phụ */
    lv_point_t size;
    lv_text_get_size(&size, album->name, f, -1, 0, 360, LV_TEXT_FLAG_NONE);
    int high = LV_MIN(size.y, 2 * f->line_height);
    lv_obj_t *l = lbl(h, f, MUSIC_INK, 40, 202 - high, album->name);
    lv_obj_set_style_text_letter_space(l, -1, 0);
    lv_label_set_long_mode(l, LV_LABEL_LONG_DOT);
    lv_obj_set_size(l, 360, high);
    l = text_at(h, FONT_BODY, MUSIC_INK, 41, 226, album->sub);
    lv_label_set_long_mode(l, LV_LABEL_LONG_DOT);
    lv_obj_set_size(l, 360, FONT_BODY->line_height);
    lv_obj_set_style_text_opa(l, 204, 0);

    play = pill(h, 40, 164, press_play);
    play_icon = lbl(play, icon_font(40), MUSIC_DARK, 22, 14, "");
    play_text = lbl(play, fonts_make(28), MUSIC_DARK, 68, (68 - fonts_make(28)->line_height) / 2, "");
    shuffle = pill(h, 220, 84, press_shuffle);
    lv_obj_center(ink(lbl(shuffle, icon_font(40), MUSIC_INK, 0, 0, icon_utf8("shuffle-variant"))));
}

static lv_obj_t *cell(lv_obj_t *p, const lv_font_t *f, int x, int y, int w, const char *t)
{
    lv_obj_t *l = ink(lbl(p, f, MUSIC_INK, x, y, t));
    lv_label_set_long_mode(l, LV_LABEL_LONG_DOT);
    lv_obj_set_size(l, w, f->line_height);
    return l;
}

static void create_row(int i)
{
    const track_t *s = library_song_at(album, i);
    char text[16];
    lv_obj_t *r = box(view, 720, ROW, MUSIC_INK), *l;
    lv_obj_set_pos(r, 0, HEAD + i * ROW);
    lv_obj_set_style_radius(r, 0, 0);
    lv_obj_set_style_opa(r, LV_OPA_50, LV_STATE_PRESSED);
    lv_obj_add_event_cb(r, press_row, LV_EVENT_CLICKED, (void *)(intptr_t)i);
    if (theme_get() != THEME_BAY) lv_obj_add_event_cb(r, draw_row, LV_EVENT_DRAW_MAIN, (void *)(intptr_t)i);
    lv_snprintf(text, sizeof(text), "%d", i + 1);
    l = cell(r, fonts_make(28), 28, (ROW - fonts_make(28)->line_height) / 2, 52, text);
    lv_obj_set_style_text_align(l, LV_TEXT_ALIGN_CENTER, 0);
    lv_obj_set_style_text_opa(l, 153, 0);
    cell(r, FONT_TITLE, 100, 42 - (FONT_TITLE->line_height - FONT_TITLE->base_line), 470, s->title);
    lv_obj_set_style_text_opa(cell(r, fonts_make(22), 100, 73 - (fonts_make(22)->line_height - fonts_make(22)->base_line), 470, s->artist), 179, 0);
    lv_snprintf(text, sizeof(text), s->seconds ? "%d:%02d" : "", s->seconds / 60, s->seconds % 60);
    l = cell(r, FONT_BODY, 588, (ROW - FONT_BODY->line_height) / 2, 100, text);
    lv_obj_set_style_text_align(l, LV_TEXT_ALIGN_RIGHT, 0);
    lv_obj_set_style_text_opa(l, 179, 0);
    light(i, false);
}

static void build(void)
{
    count = library_count(album);
    lit = -1;
    page = box(root, 720, 720, MUSIC_DARK);
    lv_obj_set_style_radius(page, 0, 0);
    lv_obj_set_style_text_color(page, MUSIC_INK, 0);
    view = box(page, 720, 720, MUSIC_DARK);
    lv_obj_set_style_radius(view, 0, 0);
    if (theme_get() != THEME_BAY) {
        if (city_on()) city_back(root, (city_t){ .tint = 0x4a37a0, .opa = 40 });
        else lv_obj_add_event_cb(page, draw_page, LV_EVENT_DRAW_MAIN, NULL);
        lv_obj_set_style_bg_opa(page, 0, 0);
        lv_obj_set_style_bg_opa(view, 0, 0);
    }
    lv_obj_add_flag(view, LV_OBJ_FLAG_SCROLLABLE);
    lv_obj_set_scroll_dir(view, LV_DIR_VER);
    lv_obj_remove_flag(view, LV_OBJ_FLAG_SCROLL_ELASTIC);
    lv_obj_add_event_cb(view, scrolled, LV_EVENT_SCROLL, NULL);
    create_head();
    for (int i = 0; i < count; i++) create_row(i);
    if (count < 0) text_at(view, FONT_TITLE, MUSIC_INK, 40, HEAD + 60, count == -1 ? tr("Đang tải các bài") : tr("Chưa tải được, kiểm tra Wi-Fi rồi mở lại"));
    bars = box(view, 34, 34, MUSIC_DARK);
    lv_obj_set_x(bars, 37);
    lv_obj_set_style_bg_opa(bars, 0, 0);
    lv_obj_remove_flag(bars, LV_OBJ_FLAG_CLICKABLE);
    lv_obj_add_flag(bars, LV_OBJ_FLAG_HIDDEN);
    for (int i = 0; i < 4; i++) {
        bar[i] = box(bars, 6, 8, lit_ink());
        lv_obj_set_style_radius(bar[i], 0, 0);
        lv_obj_align(bar[i], LV_ALIGN_BOTTOM_LEFT, i * 9, 0);
    }

    lv_obj_t *top = box(page, 720, BAR, lv_color_hex(album->color));      /* che phần đang cuộn phía sau */
    lv_obj_set_style_radius(top, 0, 0);
    if (theme_get() != THEME_BAY) lv_obj_add_event_cb(top, draw_sky, LV_EVENT_DRAW_MAIN_END, NULL);
    name = cell(top, fonts_make(34), 92, 63 - (fonts_make(34)->line_height - fonts_make(34)->base_line), 520, album->name);
    header_btn(top, 8, 8, "chevron-left", back);
    mic_btn = wake_mic(top, 624);
    lv_obj_set_y(mic_btn, 8);                 /* thẳng hàng với nút bên cạnh */
    minibar_create(page);

    lit = -1;
    refresh();
    if (jump && lit > 0) {
        lv_obj_update_layout(view);
        lv_obj_scroll_to_y(view, LV_MIN(HEAD + (lit - 1) * ROW - BAR, HEAD + count * ROW - lv_obj_get_height(view)), LV_ANIM_OFF);
    }
    refresh();
}

static void create(lv_obj_t *parent)
{
    root = parent;
    build();
    timer = lv_timer_create(tick, 200, NULL);
}

static void destroy(void) { lv_timer_delete(timer); }

void list_open(const album_t *a)
{
    album = library_open(a);
    jump = library_current(album) >= 0;
    screen_open(&screen_music_list);
}

const screen_t screen_music_list = { .create = create, .destroy = destroy, .ring = { 0x8f2730, 0xc23a3f } };
