#include "city.h"
#include "land.h"
#include "paint.h"
#include "scene.h"
#include "stage.h"
#include "widgets.h"

extern const unsigned char boat_data[];
extern const size_t boat_size;

static void free_picture(lv_event_t *e) { lv_draw_buf_destroy(lv_event_get_user_data(e)); }

lv_obj_t *stage_picture(lv_obj_t *p, const unsigned char *png, size_t size, bool alpha)
{
    lv_obj_t *img = lv_image_create(p);
    lv_draw_buf_t *buf = scene_decode(png, size, alpha);
    if (!buf) return img;
    lv_image_set_src(img, buf);
    lv_obj_add_event_cb(img, free_picture, LV_EVENT_DELETE, buf);
    return img;
}

void stage_backdrop(lv_obj_t *root, const unsigned char *png, size_t size) { stage_picture(root, png, size, false); }

lv_obj_t *stage_title(lv_obj_t *root, int px, int x, int baseline, const char *text)
{
    lv_obj_t *l = text_at(root, fonts_make(px), STAGE_INK, x, baseline, text);
    lv_obj_set_style_text_letter_space(l, -px * 3 / 100, 0);
    lv_label_set_long_mode(l, LV_LABEL_LONG_DOT);
    lv_obj_set_size(l, 696 - x, fonts_make(px)->line_height);
    return squeeze(l, 696 - x);
}

lv_obj_t *stage_text(lv_obj_t *root, int x, int baseline, const char *text)
{
    lv_obj_t *l = text_at(root, FONT_TITLE, STAGE_INK, x, baseline, text);
    lv_obj_set_style_text_line_space(l, 36 - FONT_TITLE->line_height, 0);
    return l;
}

lv_obj_t *stage_button(lv_obj_t *root, int x, int y, int w, int h, lv_color_t bg, lv_event_cb_t cb)
{
    lv_obj_t *b = box(root, w, h, bg);
    lv_obj_set_pos(b, x, y);
    lv_obj_set_style_radius(b, 30, 0);
    lv_obj_set_style_opa(b, LV_OPA_70, LV_STATE_PRESSED);
    lv_obj_add_flag(b, LV_OBJ_FLAG_CLICKABLE);
    lv_obj_add_event_cb(b, cb, LV_EVENT_CLICKED, NULL);
    return b;
}

lv_obj_t *stage_header_btn(lv_obj_t *root, int x, int y, const char *icon, lv_event_cb_t cb)
{
    lv_obj_t *b = header_btn(root, x, y, icon, cb);
    lv_obj_set_style_text_color(b, STAGE_INK, 0);
    return b;
}

lv_obj_t *stage_input(lv_obj_t *root, int y, int w, int h, int px, bool bad)
{
    lv_font_t *f = fonts_make(px);
    lv_color_t ink = bad ? STAGE_INK : lv_color_hex(0x1a1530);
    lv_obj_t *ta = lv_textarea_create(root);
    lv_obj_set_pos(ta, 24, y);
    lv_obj_set_size(ta, w, h);
    lv_textarea_set_one_line(ta, true);
    lv_obj_set_style_text_font(ta, f, 0);
    lv_obj_set_style_text_color(ta, ink, 0);
    lv_obj_set_style_text_color(ta, lv_color_mix(ink, bad ? STAGE_RED : STAGE_INK, 128), LV_PART_TEXTAREA_PLACEHOLDER);
    lv_obj_set_style_bg_color(ta, bad ? STAGE_RED : STAGE_INK, 0);
    lv_obj_set_style_bg_opa(ta, LV_OPA_COVER, 0);
    lv_obj_set_style_border_width(ta, 0, 0);
    lv_obj_set_style_border_width(ta, 0, LV_STATE_FOCUSED);
    lv_obj_set_style_outline_width(ta, 0, LV_STATE_FOCUSED);
    lv_obj_set_style_radius(ta, 30, 0);
    lv_obj_set_style_pad_hor(ta, 32, 0);
    lv_obj_set_style_pad_ver(ta, (h - f->line_height) / 2, 0);
    /* Con trỏ: vạch dọc 3 px. Phải đặt cho cả LV_STATE_FOCUSED vì theme có style con trỏ riêng ở trạng thái đó */
    const lv_style_selector_t CUR = LV_PART_CURSOR | LV_STATE_FOCUSED;
    lv_obj_set_style_bg_opa(ta, LV_OPA_TRANSP, CUR);
    lv_obj_set_style_border_side(ta, LV_BORDER_SIDE_LEFT, CUR);
    lv_obj_set_style_border_width(ta, 3, CUR);
    lv_obj_set_style_border_color(ta, ink, CUR);
    lv_obj_set_style_border_opa(ta, LV_OPA_COVER, CUR);
    lv_obj_set_style_anim_duration(ta, 500, CUR);
    lv_obj_add_state(ta, LV_STATE_FOCUSED);
    lv_obj_send_event(ta, LV_EVENT_FOCUSED, NULL);                   /* bật nhấp nháy (add_state không gửi sự kiện) */
    return ta;
}

static void move(void *o, int32_t x) { lv_obj_set_x(o, x); }

/* Ruộng bậc thang: cò lội ngang ruộng nước, để lại vòng nước. Thành phố: xe bay để lại vệt sáng */
static void draw_paddy(lv_event_t *e)
{
    lv_layer_t *l = lv_event_get_layer(e);
    const land_t *c = land();
    paint_rect(l, 0, 0, 720, 410, 0, c->sky[0]);
    land_sun(l, c, 545, 372, 100);
    land_rain(l, c);
    land_house(l, 58, 295, 100);
    land_tier(l, c, 394, 0, c->tier[2]);
    land_tier(l, c, 424, 1, c->water);
    land_glint(l, c, 430, 470, 190);
    land_glint(l, c, 480, 500, 120);
    land_glint(l, c, 60, 520, 140);
    land_glint(l, c, 330, 560, 90);
    land_tier(l, c, 610, 0, c->tier[7]);
}

static void draw_walker(lv_event_t *e)
{
    static const struct { int x, y, w; } RIPPLE[] = { { 206, 146, 68 }, { 146, 150, 48 }, { 100, 153, 32 } };
    lv_layer_t *l = lv_event_get_layer(e);
    lv_area_t a;
    lv_obj_get_coords(lv_event_get_target_obj(e), &a);
    if (land_on()) {
        for (int i = 0; i < 3; i++) land_glint(l, land(), a.x1 + RIPPLE[i].x, a.y1 + RIPPLE[i].y, RIPPLE[i].w);
        land_stork(l, a.x1 + 240, a.y1 + 146, 105);
        return;
    }
    for (int i = 0; i < 3; i++) city_shade(l, a.x1 + i * 56, a.y1 + 88, 50, 5, 0x8ff0ff, 20 + i * 25);
    city_car(l, a.x1 + 240, a.y1 + 82, 113, 0x8ff0ff);
}

void stage_sail(lv_obj_t *root, const unsigned char *png, size_t size, uint32_t boat, uint32_t foam, const char *name, const char *doing)
{
    static const struct { int x, y, w, opa; } WAKE[] = { { 128, 88, 90, 204 }, { 58, 91, 46, 153 }, { 8, 94, 22, 102 } };
    bool bay = theme_get() == THEME_BAY;
    if (bay) stage_backdrop(root, png, size);
    if (city_on()) city_back(root, (city_t){ .clear = 720, .dim = 34 });
    if (land_on()) lv_obj_add_event_cb(box(root, 720, 720, lv_color_black()), draw_paddy, LV_EVENT_DRAW_MAIN_END, NULL);
    bool fits = lv_text_get_width(name, lv_strlen(name), fonts_make(100), -3) <= 660;
    stage_title(root, fits ? 100 : 54, 36, 168, name);
    stage_text(root, 42, 233, doing);

    lv_obj_t *ship = lv_obj_create(root);
    lv_obj_remove_style_all(ship);
    lv_obj_set_pos(ship, 0, 338);
    lv_obj_set_size(ship, 330, 100);
    lv_obj_remove_flag(ship, LV_OBJ_FLAG_SCROLLABLE | LV_OBJ_FLAG_CLICKABLE);
    if (!bay) {
        lv_obj_set_pos(ship, 0, land_on() ? 300 : 380);
        lv_obj_set_height(ship, 164);
        lv_obj_add_event_cb(ship, draw_walker, LV_EVENT_DRAW_MAIN, NULL);
    }
    for (int i = 0; bay && i < 3; i++) {
        lv_obj_t *w = box(ship, WAKE[i].w, 5, lv_color_hex(foam));
        lv_obj_set_pos(w, WAKE[i].x, WAKE[i].y);
        lv_obj_set_style_radius(w, 2, 0);
        lv_obj_set_style_bg_opa(w, (lv_opa_t)WAKE[i].opa, 0);
    }
    if (bay) {
        lv_obj_t *b = stage_picture(ship, boat_data, boat_size, true);
        lv_obj_set_pos(b, 236, 0);
        lv_obj_set_style_image_recolor(b, lv_color_hex(boat), 0);
        lv_obj_set_style_image_recolor_opa(b, LV_OPA_COVER, 0);
    }

    lv_anim_t a;
    lv_anim_init(&a);
    lv_anim_set_var(&a, ship);
    lv_anim_set_exec_cb(&a, move);
    lv_anim_set_values(&a, -190, 720);
    lv_anim_set_duration(&a, 22000);
    lv_anim_set_repeat_count(&a, LV_ANIM_REPEAT_INFINITE);
    lv_anim_start(&a);
}
