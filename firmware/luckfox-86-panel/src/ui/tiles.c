#include "tiles.h"
#include "countdown.h"
#include "disc.h"
#include "home_data.h"
#include "screens.h"
#include "widgets.h"
#include <string.h>

#define W 672
#define H 272
#define GAP 14
#define SIDE 264
#define DARK lv_color_hex(0x1a1530)

home_data_t home_data;

int music_played(void)
{
    return (int)((home_data.music.paused ? home_data.music.paused : time(NULL)) - home_data.music.start);
}

static lv_obj_t *area, *count_tile, *count_lbl;
static home_data_t shown;
static bool fresh;
static char count_name[80];                   /* rỗng: không hẹn giờ */
static uint32_t *disc_px;
static lv_image_dsc_t disc_dsc;

static lv_obj_t *tile(int x, int y, int w, int h, lv_color_t bg)
{
    lv_obj_t *o = box(area, w, h, bg);
    lv_obj_set_style_radius(o, 28, 0);
    lv_obj_set_pos(o, x, y);
    lv_obj_remove_flag(o, LV_OBJ_FLAG_CLICKABLE);
    return o;
}

static void open_music(lv_event_t *e) { (void)e; screen_open(&screen_music); }
static void open_timer(lv_event_t *e) { (void)e; screen_open(&screen_timer); }

static void music_tile(int w)
{
    uint32_t color = home_data.music.color;
    lv_obj_t *o = tile(0, 0, w, H, lv_color_hex(color));
    lv_obj_add_flag(o, LV_OBJ_FLAG_CLICKABLE);
    lv_obj_add_event_cb(o, open_music, LV_EVENT_CLICKED, NULL);
    const int dw = 184;
    disc_px = lv_malloc(dw * H * 4);
    disc_render(disc_px, dw, H, dw - 44, 136, 138, color, home_data.music.accent, 28);
    disc_dsc = (lv_image_dsc_t){ .header = { .magic = LV_IMAGE_HEADER_MAGIC, .cf = LV_COLOR_FORMAT_ARGB8888, .w = dw, .h = H, .stride = dw * 4 },
                                 .data_size = dw * H * 4, .data = (uint8_t *)disc_px };
    lv_obj_t *d = lv_image_create(o);
    lv_image_set_src(d, &disc_dsc);
    lv_obj_set_pos(d, w - dw, 0);

    lv_font_t *f = fonts_make(42);
    lv_obj_t *t = text_at(o, f, lv_color_hex(0xfff3e2), 26, 64, home_data.music.title);
    lv_obj_set_style_text_line_space(t, 50 - f->line_height, 0);
    lv_label_set_long_mode(t, LV_LABEL_LONG_DOT);
    lv_obj_set_size(t, 230, 50 + f->line_height);
    t = text_at(o, FONT_BODY, lv_color_hex(0xfff3e2), 26, 240, home_data.music.artist);
    lv_label_set_long_mode(t, LV_LABEL_LONG_DOT);
    lv_obj_set_size(t, w - dw - 40, FONT_BODY->line_height);
}

/* Số ở trên, nhãn ở dưới; ô rộng (không có nhạc) dùng chữ lớn hơn */
static lv_obj_t *number_tile(lv_obj_t *o, int w, int h, bool large, const char *num, const char *text)
{
    int top = (h - (large ? 112 : 88)) / 2;
    lv_obj_t *n = text_at(o, fonts_make(large ? 64 : 50), DARK, 22, top + (large ? 61 : 46), num);
    lv_font_t *f = large ? fonts_make(28) : FONT_BODY;
    lv_obj_t *t = text_at(o, f, DARK, 22, top + (large ? 104 : 80), text);
    lv_label_set_long_mode(t, LV_LABEL_LONG_DOT);
    lv_obj_set_size(t, w - 44, f->line_height);
    return n;
}

/* Phần thời gian còn lại */
static void draw_left(lv_event_t *e)
{
    int i = countdown_next();
    if (i < 0) return;
    int total = LV_MAX(countdown[i].total, 1);
    lv_area_t part;
    lv_obj_get_coords(lv_event_get_target_obj(e), &part);
    part.x2 = part.x1 + lv_area_get_width(&part) * LV_MIN(countdown_left(i), total) / total - 1;
    draw_part(e, lv_color_hex(0x7fe0b8), 28, &part);
}

static void clear(void)
{
    lv_obj_clean(area);
    count_tile = NULL;
    lv_free(disc_px);
    disc_px = NULL;
}

static void build(void)
{
    bool music = home_data.music.on, rem = home_data.reminder.on, cnt = count_name[0];
    int side = rem + cnt;
    clear();
    if (music) music_tile(side ? W - SIDE - GAP : W);
    int w = music ? SIDE : side == 2 ? (W - GAP) / 2 : W, h = music && side == 2 ? (H - GAP) / 2 : H;
    int x = music ? W - SIDE : 0, y = 0;
    if (rem) {
        number_tile(tile(x, y, w, h, lv_color_hex(0xffc15a)), w, h, !music, home_data.reminder.at, home_data.reminder.text);
        if (music) y = H - h;
        else x = W - w;
    }
    if (cnt) {
        count_tile = tile(x, y, w, h, lv_color_hex(0x4b9c80));
        lv_obj_add_flag(count_tile, LV_OBJ_FLAG_CLICKABLE);
        lv_obj_add_event_cb(count_tile, open_timer, LV_EVENT_CLICKED, NULL);
        lv_obj_add_event_cb(count_tile, draw_left, LV_EVENT_DRAW_MAIN_END, NULL);
        count_lbl = number_tile(count_tile, w, h, !music, "", count_name);
    }
}

bool tiles_update(void)
{
    int next = countdown_next();
    char name[80];
    countdown_name(next, name, sizeof(name));
    if (!fresh || memcmp(&shown, &home_data, sizeof(shown)) || strcmp(name, count_name)) {
        lv_strcpy(count_name, name);
        shown = home_data;
        fresh = true;
        build();
    }
    if (count_tile) {
        char now[16];
        countdown_text(next, now, sizeof(now));
        if (strcmp(now, lv_label_get_text(count_lbl))) {
            lv_label_set_text(count_lbl, now);
            lv_obj_invalidate(count_tile);
        }
    }
    return home_data.music.on || home_data.reminder.on || next >= 0;
}

void tiles_show(bool on)
{
    if (on) lv_obj_remove_flag(area, LV_OBJ_FLAG_HIDDEN);
    else lv_obj_add_flag(area, LV_OBJ_FLAG_HIDDEN);
}

void tiles_create(lv_obj_t *root)
{
    area = lv_obj_create(root);
    lv_obj_remove_style_all(area);
    lv_obj_set_pos(area, 24, 424);
    lv_obj_set_size(area, W, H);
    lv_obj_remove_flag(area, LV_OBJ_FLAG_SCROLLABLE | LV_OBJ_FLAG_CLICKABLE);
    fresh = false;
}

void tiles_destroy(void) { clear(); }
