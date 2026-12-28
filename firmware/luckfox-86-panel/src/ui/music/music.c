/* Màn nhạc: nền theo màu bài hát, đĩa lớn tràn mép, tên bài, thanh tua và hàng nút. Thiết kế: docs/giao-dien.md */
#include "city.h"
#include "disc.h"
#include "lang.h"
#include "land.h"
#include "lyrics.h"
#include "music_data.h"
#include "music_parts.h"
#include "paint.h"
#include "screens.h"
#include "speakers.h"
#include "widgets.h"
#include <string.h>

#define PIC_X 198                            /* đĩa: tâm 490,164, bán kính 292 */
#define PIC_W (720 - PIC_X)
#define PIC_H 458
#define BAR_X 40
#define BAR_Y 570
#define BAR_W 640
#define OFF 128                               /* xáo trộn, lặp: mờ khi tắt */

static lv_obj_t *page, *disc, *title, *artist, *progress, *knob, *clock_lbl, *play, *shuffle, *repeat, *mic_btn, *words_btn, *speaker_btn, *speaker_lbl;
static int seek = -1;                         /* giây đang kéo tới; -1: không kéo */
static lv_timer_t *timer;
static uint32_t *px;
static lv_image_dsc_t dsc;
static uint32_t color;

static void show_progress(void)
{
    char text[32];
    int length = LV_MAX(music_now()->length, 1), at = LV_CLAMP(0, seek >= 0 ? seek : music_now()->at, length), w = BAR_W * at / length;
    lv_snprintf(text, sizeof(text), "%d:%02d / %d:%02d", at / 60, at % 60, length / 60, length % 60);
    set_text(clock_lbl, text);
    if (w == lv_obj_get_style_width(progress, 0)) return;
    lv_obj_set_width(progress, w);
    lv_obj_set_x(knob, BAR_X + w - 13);
}

/* Nút loa Bluetooth: đang dùng loa nào thì sáng lên và ghi tên loa đó. Chạm để chọn nơi phát */
static void show_speaker(void)
{
    const speakers_t *s = speakers();
    const char *name = s->linking >= 0 ? tr("Đang nối") : s->on >= 0 ? speaker_at(s->on)->name : "";
    lv_obj_set_x(speaker_btn, lv_obj_has_flag(words_btn, LV_OBJ_FLAG_HIDDEN) ? 40 : 52 + lv_obj_get_style_width(words_btn, 0));
    if (!strcmp(lv_label_get_text(speaker_lbl), name) && lv_obj_get_style_width(speaker_btn, 0) > 0) return;
    const lv_font_t *f = lv_obj_get_style_text_font(speaker_lbl, 0);
    int w = LV_MIN(lv_text_get_width(name, lv_strlen(name), f, 0) + 1, 240);
    lv_obj_set_size(speaker_lbl, w, f->line_height);
    set_text(speaker_lbl, name);
    lv_obj_set_width(speaker_btn, name[0] ? 68 + w + 26 : 84);
    music_pill(speaker_btn, name[0], 0x1a1530, 7);
}

static void tick(lv_timer_t *t)
{
    (void)t;
    if (!music_now()->on) { screen_open(&screen_home); return; }
    wake_mic_update(mic_btn);
    if (color != music_now()->color) {
        color = music_now()->color;
        lv_obj_set_style_bg_color(page, lv_color_hex(color), 0);
        if (city_on()) city_back(lv_obj_get_parent(page), (city_t){ .tint = color, .opa = 42 });
        disc_render(px, PIC_W, PIC_H, 490 - PIC_X, 164, 292, color, music_now()->accent, 0, theme_get() != THEME_BAY);
        music_label_draw(disc);
        lv_obj_invalidate(disc);
    }
    set_text(title, music_now()->title);
    set_text(artist, music_now()->artist);
    show_progress();
    show(words_btn, lyrics_now());
    show_speaker();
    speaker_sheet_update();
    set_text(play, icon_utf8(music_now()->paused ? "play" : "pause"));
    lv_obj_set_style_text_color(play, land_on() ? MUSIC_DARK : lv_color_hex(color), 0);
    lv_obj_set_style_text_opa(shuffle, music_now()->shuffle ? LV_OPA_COVER : OFF, 0);
    lv_obj_set_style_text_opa(repeat, music_now()->repeat ? LV_OPA_COVER : OFF, 0);
}

static void back(lv_event_t *e) { (void)e; screen_back(); }
static void queue(lv_event_t *e) { (void)e; const album_t *a = library_playing(); if (a) list_open(a); }
static void open_lyrics(lv_event_t *e) { (void)e; if (lyrics_now()) screen_open(&screen_lyrics); }
static void open_speaker(lv_event_t *e) { (void)e; speaker_sheet_open(page); }
static void find(lv_event_t *e) { (void)e; screen_open(&screen_music_search); }

static lv_obj_t *bar(lv_color_t c, lv_opa_t opa)
{
    lv_obj_t *b = box(page, BAR_W, 10, c);
    lv_obj_set_pos(b, BAR_X, BAR_Y);
    lv_obj_remove_flag(b, LV_OBJ_FLAG_CLICKABLE);
    lv_obj_set_style_radius(b, 5, 0);
    lv_obj_set_style_bg_opa(b, opa, 0);
    return b;
}

static void press(lv_event_t *e)
{
    music_command((music_cmd_t)(intptr_t)lv_event_get_user_data(e), 0);
    tick(NULL);
}

/* Kéo thì chỉ dời vạch; thả tay mới tua */
static void drag(lv_event_t *e)
{
    lv_point_t p;
    lv_indev_get_point(lv_indev_active(), &p);
    seek = music_now()->length * LV_CLAMP(0, p.x - BAR_X, BAR_W) / BAR_W;
    if (lv_event_get_code(e) != LV_EVENT_PRESSING) {
        music_command(MUSIC_SEEK, seek);
        seek = -1;
    }
    show_progress();
}

/* Nút tròn 100 px, tâm x,652; trả về nhãn icon */
static lv_obj_t *button(int x, int px, const char *icon, music_cmd_t cmd)
{
    lv_obj_t *b = box(page, 100, 100, MUSIC_KEY);
    lv_obj_set_pos(b, x - 50, 602);
    lv_obj_set_style_radius(b, LV_RADIUS_CIRCLE, 0);
    lv_obj_set_style_bg_opa(b, cmd == MUSIC_PAUSE ? LV_OPA_COVER : 0, 0);
    lv_obj_set_style_opa(b, LV_OPA_50, LV_STATE_PRESSED);
    lv_obj_add_event_cb(b, press, LV_EVENT_CLICKED, (void *)(intptr_t)cmd);
    lv_obj_t *l = ink(lbl(b, icon_font(px), C_TEXT, 0, 0, icon_utf8(icon)));
    lv_obj_center(l);
    return l;
}

static void create_controls(lv_color_t ink_color)
{
    bar(MUSIC_DARK, 115);                     /* 45 % */
    progress = bar(MUSIC_KEY, LV_OPA_COVER);
    knob = box(page, 26, 26, MUSIC_KEY);
    lv_obj_set_style_radius(knob, LV_RADIUS_CIRCLE, 0);
    lv_obj_set_pos(knob, BAR_X - 13, BAR_Y - 8);
    lv_obj_remove_flag(knob, LV_OBJ_FLAG_CLICKABLE);
    lv_obj_t *hit = box(page, 720, 56, ink_color);      /* vùng chạm rộng hơn thanh */
    lv_obj_set_style_bg_opa(hit, 0, 0);
    lv_obj_set_pos(hit, 0, BAR_Y - 24);
    lv_obj_add_event_cb(hit, drag, LV_EVENT_PRESSING, NULL);
    lv_obj_add_event_cb(hit, drag, LV_EVENT_RELEASED, NULL);
    lv_obj_add_event_cb(hit, drag, LV_EVENT_PRESS_LOST, NULL);
    seek = -1;
    shuffle = button(84, 40, "shuffle-variant", MUSIC_SHUFFLE);
    button(212, 64, "skip-previous", MUSIC_PREV);
    play = button(360, 64, "pause", MUSIC_PAUSE);
    button(508, 64, "skip-next", MUSIC_NEXT);
    repeat = button(636, 40, "repeat", MUSIC_REPEAT);
}

/* Ruộng bậc thang: trời ở sau đĩa, ba bậc ruộng che phần dưới đĩa */
static void draw_sky(lv_event_t *e)
{
    lv_layer_t *l = lv_event_get_layer(e);
    paint_rect(l, 0, 0, 720, 400, 0, land()->sky[0]);
    land_sun(l, land(), 490, 300, 105);
    land_rain(l, land());
}

static void draw_ground(lv_event_t *e)
{
    static const int AT[3][2] = { { 372, 4 }, { 554, 5 }, { 600, 7 } };
    for (int i = 0; i < 3; i++) land_tier(lv_event_get_layer(e), land(), AT[i][0], i + 1, land()->tier[AT[i][1]]);
}

static void create(lv_obj_t *root)
{
    lv_color_t ink = MUSIC_INK;
    page = box(root, 720, 720, ink);
    lv_obj_set_style_radius(page, 0, 0);
    lv_obj_set_style_text_color(page, ink, 0);
    if (theme_get() != THEME_BAY) lv_obj_set_style_bg_opa(page, 0, 0);
    if (land_on()) lv_obj_add_event_cb(page, draw_sky, LV_EVENT_DRAW_MAIN, NULL);
    px = lv_malloc(PIC_W * PIC_H * 4);
    dsc = (lv_image_dsc_t){ .header = { .magic = LV_IMAGE_HEADER_MAGIC, .cf = theme_get() == THEME_BAY ? LV_COLOR_FORMAT_XRGB8888 : LV_COLOR_FORMAT_ARGB8888, .w = PIC_W, .h = PIC_H, .stride = PIC_W * 4 },
                            .data_size = PIC_W * PIC_H * 4, .data = (uint8_t *)px };
    disc = lv_image_create(page);
    lv_image_set_src(disc, &dsc);
    lv_obj_set_pos(disc, PIC_X, 0);
    music_label(disc, 490 - PIC_X, 164, 146, 100);
    lv_obj_add_flag(disc, LV_OBJ_FLAG_CLICKABLE);
    lv_obj_add_event_cb(disc, open_lyrics, LV_EVENT_CLICKED, NULL);
    if (land_on()) {
        lv_obj_t *ground = box(page, 720, 720 - 360, ink);
        lv_obj_set_y(ground, 360);
        lv_obj_set_style_bg_opa(ground, 0, 0);
        lv_obj_remove_flag(ground, LV_OBJ_FLAG_CLICKABLE);
        lv_obj_add_event_cb(ground, draw_ground, LV_EVENT_DRAW_MAIN, NULL);
    }
    words_btn = box(page, 136, 68, lv_color_hex(0x1a1530));      /* chỉ hiện khi bài có lời */
    music_pill(words_btn, false, 0x1a1530, 7);
    lv_obj_set_pos(words_btn, 40, 336);
    lv_obj_set_style_radius(words_btn, 34, 0);
    lv_obj_set_style_opa(words_btn, LV_OPA_50, LV_STATE_PRESSED);
    lv_obj_add_event_cb(words_btn, open_lyrics, LV_EVENT_CLICKED, NULL);
    lbl(words_btn, icon_font(36), ink, 22, 16, icon_utf8("format-quote-close"));
    lv_obj_t *words = lbl(words_btn, fonts_make(28), ink, 66, (68 - fonts_make(28)->line_height) / 2, tr("Lời"));
    lv_obj_update_layout(words);
    lv_obj_set_width(words_btn, 66 + lv_obj_get_width(words) + 23);
    speaker_btn = box(page, 0, 68, MUSIC_DARK);
    lv_obj_set_y(speaker_btn, 336);
    lv_obj_set_style_radius(speaker_btn, 34, 0);
    lv_obj_set_style_opa(speaker_btn, LV_OPA_50, LV_STATE_PRESSED);
    lv_obj_add_event_cb(speaker_btn, open_speaker, LV_EVENT_CLICKED, NULL);
    show(speaker_btn, speakers()->ready);
    lbl(speaker_btn, icon_font(38), ink, 23, 15, icon_utf8("speaker-bluetooth"));
    lv_obj_remove_local_style_prop(lv_obj_get_child(speaker_btn, 0), LV_STYLE_TEXT_COLOR, 0);
    speaker_lbl = lbl(speaker_btn, fonts_make(28), ink, 68, (68 - fonts_make(28)->line_height) / 2, "");
    lv_obj_remove_local_style_prop(speaker_lbl, LV_STYLE_TEXT_COLOR, 0);
    lv_label_set_long_mode(speaker_lbl, LV_LABEL_LONG_DOT);
    lv_font_t *big = fonts_make(72);
    title = text_at(page, big, ink, 40, 488, "");
    lv_obj_set_style_text_letter_space(title, -2, 0);
    lv_label_set_long_mode(title, LV_LABEL_LONG_DOT);
    lv_obj_set_size(title, BAR_W, big->line_height);
    artist = text_at(page, FONT_TITLE, ink, 42, 536, "");
    lv_label_set_long_mode(artist, LV_LABEL_LONG_DOT);
    lv_obj_set_size(artist, 440, FONT_TITLE->line_height);
    clock_lbl = text_at(page, FONT_BODY, ink, 480, 533, "");
    lv_obj_set_width(clock_lbl, 200);
    lv_obj_set_style_text_align(clock_lbl, LV_TEXT_ALIGN_RIGHT, 0);
    create_controls(ink);
    header_btn(page, 8, 8, "chevron-left", back);
    header_btn(page, 96, 8, "magnify", find);
    if (library_playing()) header_btn(page, 624, 8, "playlist-music", queue);
    mic_btn = wake_mic(page, library_playing() ? 184 : 624);      /* chỗ cũ dành cho nút danh sách */
    lv_obj_set_y(mic_btn, 8);
    color = ~0u;
    tick(NULL);
    timer = lv_timer_create(tick, 200, NULL);
}

static void destroy(void)
{
    lv_timer_delete(timer);
    lv_free(px);
}

const screen_t screen_music = { .create = create, .destroy = destroy, .ring = { 0x8f2730, 0xc23a3f } };
