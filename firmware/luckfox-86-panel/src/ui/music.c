/* Màn nhạc: nền theo màu bài hát, đĩa lớn tràn mép, tên bài và tiến độ. Thiết kế: docs/giao-dien.md */
#include "disc.h"
#include "home_data.h"
#include "screens.h"
#include "widgets.h"
#include <string.h>

#define PIC_X 198                            /* đĩa: tâm 490,222, bán kính 292 */
#define PIC_W (720 - PIC_X)
#define PIC_H 516
#define BAR_W 640

static lv_obj_t *page, *disc, *title, *artist, *progress, *mic_btn;
static lv_timer_t *timer;
static uint32_t *px;
static lv_image_dsc_t dsc;
static uint32_t color;

static void tick(lv_timer_t *t)
{
    (void)t;
    if (!home_data.music.on) { screen_open(&screen_home); return; }
    wake_mic_update(mic_btn);
    if (color != home_data.music.color) {
        color = home_data.music.color;
        lv_obj_set_style_bg_color(page, lv_color_hex(color), 0);
        disc_render(px, PIC_W, PIC_H, 490 - PIC_X, 222, 292, color, home_data.music.accent, 0);
        lv_obj_invalidate(disc);
    }
    if (strcmp(lv_label_get_text(title), home_data.music.title)) lv_label_set_text(title, home_data.music.title);
    if (strcmp(lv_label_get_text(artist), home_data.music.artist)) lv_label_set_text(artist, home_data.music.artist);
    int played = (int)((home_data.music.paused ? home_data.music.paused : time(NULL)) - home_data.music.start), length = LV_MAX(home_data.music.length, 1);
    int w = BAR_W * LV_CLAMP(0, played, length) / length;
    if (w != lv_obj_get_style_width(progress, 0)) lv_obj_set_width(progress, w);
}

static void back(lv_event_t *e) { (void)e; screen_open(&screen_home); }

static lv_obj_t *bar(uint32_t c, lv_opa_t opa)
{
    lv_obj_t *b = box(page, BAR_W, 10, lv_color_hex(c));
    lv_obj_set_pos(b, 40, 654);
    lv_obj_set_style_radius(b, 5, 0);
    lv_obj_set_style_bg_opa(b, opa, 0);
    return b;
}

static void create(lv_obj_t *root)
{
    lv_color_t ink = lv_color_hex(0xfff3e2);
    page = box(root, 720, 720, ink);
    lv_obj_set_style_radius(page, 0, 0);
    lv_obj_set_style_text_color(page, ink, 0);
    px = lv_malloc(PIC_W * PIC_H * 4);
    dsc = (lv_image_dsc_t){ .header = { .magic = LV_IMAGE_HEADER_MAGIC, .cf = LV_COLOR_FORMAT_XRGB8888, .w = PIC_W, .h = PIC_H, .stride = PIC_W * 4 },
                            .data_size = PIC_W * PIC_H * 4, .data = (uint8_t *)px };
    disc = lv_image_create(page);
    lv_image_set_src(disc, &dsc);
    lv_obj_set_pos(disc, PIC_X, 0);
    lv_font_t *big = fonts_make(72);
    title = text_at(page, big, ink, 40, 548, "");
    lv_obj_set_style_text_letter_space(title, -2, 0);
    lv_label_set_long_mode(title, LV_LABEL_LONG_DOT);
    lv_obj_set_size(title, BAR_W, big->line_height);
    artist = text_at(page, FONT_TITLE, ink, 42, 608, "");
    lv_label_set_long_mode(artist, LV_LABEL_LONG_DOT);
    lv_obj_set_size(artist, BAR_W, FONT_TITLE->line_height);
    bar(0x1a1530, 115);                       /* 45 % */
    progress = bar(0xfff3e2, LV_OPA_COVER);
    header_btn(page, 8, 8, "chevron-left", back);
    mic_btn = wake_mic(page, 624);
    color = ~0u;
    tick(NULL);
    timer = lv_timer_create(tick, 200, NULL);
}

static void destroy(void)
{
    lv_timer_delete(timer);
    lv_free(px);
}

const screen_t screen_music = { .create = create, .destroy = destroy };
