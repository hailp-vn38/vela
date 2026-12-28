#include "gauge.h"
#include "backlight.h"
#include "glass.h"
#include "speaker.h"
#include "widgets.h"
#include <stdlib.h>

#define DARK 0x1a1530
#define CREAM 0xfff3e2
#define SLOP 12                               /* đi quá chừng này mới tính là kéo */

gauge_t gauge_volume = { .get = speaker_volume, .set = speaker_set_volume, .color = 0x8fd3ff, .back = 0x30294f, .icon = "volume-high" };
gauge_t gauge_bright = { .get = backlight_get, .set = backlight_set, .min = BACKLIGHT_MIN, .color = 0xffc15a, .back = 0x30294f, .icon = "brightness-6" };

static void draw(lv_event_t *e)
{
    gauge_t *g = lv_event_get_user_data(e);
    lv_area_t part;
    lv_obj_get_coords(g->obj, &part);
    part.y1 = part.y2 + 1 - lv_area_get_height(&part) * g->shown / 100;
    draw_part(e, lv_color_hex(g->color), glass_on() ? LV_OPA_80 : LV_OPA_COVER, lv_obj_get_style_radius(g->obj, 0), &part);
}

void gauge_update(gauge_t *g)
{
    int v = g->get();
    if (!lv_color_eq(lv_obj_get_style_bg_color(g->obj, 0), lv_color_hex(g->back))) lv_obj_set_style_bg_color(g->obj, lv_color_hex(g->back), 0);
    if (v == g->shown) return;
    g->shown = v;
    lv_label_set_text_fmt(g->value, "%d%%", v);
    lv_obj_set_style_text_color(g->value, v > 86 ? lv_color_hex(DARK) : lv_color_white(), 0);      /* mức đã ngập tới chữ */
    lv_obj_set_style_text_color(g->sign, lv_color_hex(v < 10 ? CREAM : DARK), 0);
    lv_obj_invalidate(g->obj);
}

static void set_at(gauge_t *g, int y, bool save)
{
    lv_area_t a;
    lv_obj_get_coords(g->obj, &a);
    g->set(LV_CLAMP(g->min, (a.y2 - y) * 100 / lv_area_get_height(&a), 100), save);
    gauge_update(g);
}

static void touch(lv_event_t *e)
{
    gauge_t *g = lv_event_get_user_data(e);
    lv_event_code_t code = lv_event_get_code(e);
    lv_point_t p;
    lv_indev_get_point(lv_indev_active(), &p);
    if (code == LV_EVENT_PRESSED) { g->from = p; g->dragging = false; return; }
    if (code == LV_EVENT_PRESSING) {
        int dx = abs(p.x - g->from.x), dy = abs(p.y - g->from.y);
        if (!g->dragging && dy > SLOP && dy > dx) {
            g->dragging = true;
            lv_obj_remove_flag(g->obj, LV_OBJ_FLAG_SCROLL_CHAIN_HOR);      /* đã kéo dọc: lệch ngang cũng không vuốt màn nữa */
        }
        if (g->dragging) set_at(g, p.y, false);
        return;
    }
    if (g->dragging || code == LV_EVENT_RELEASED) set_at(g, p.y, true);    /* PRESS_LOST khi chưa kéo: đang vuốt màn */
    g->dragging = false;
    lv_obj_add_flag(g->obj, LV_OBJ_FLAG_SCROLL_CHAIN_HOR);
}

void gauge_create(lv_obj_t *p, gauge_t *g, int x, int y, int w, int h, int radius, int px, int baseline)
{
    g->obj = box(p, w, h, lv_color_hex(g->back));
    lv_obj_set_style_radius(g->obj, radius, 0);
    lv_obj_set_pos(g->obj, x, y);
    lv_obj_add_event_cb(g->obj, draw, LV_EVENT_DRAW_MAIN_END, g);
    lv_obj_add_event_cb(g->obj, touch, LV_EVENT_PRESSED, g);
    lv_obj_add_event_cb(g->obj, touch, LV_EVENT_PRESSING, g);
    lv_obj_add_event_cb(g->obj, touch, LV_EVENT_RELEASED, g);
    lv_obj_add_event_cb(g->obj, touch, LV_EVENT_PRESS_LOST, g);
    g->value = text_at(g->obj, fonts_make(px), lv_color_white(), 0, baseline, "");
    lv_obj_set_width(g->value, w);
    lv_obj_set_style_text_align(g->value, LV_TEXT_ALIGN_CENTER, 0);
    g->sign = lbl(g->obj, icon_font(56), lv_color_hex(DARK), 0, 0, icon_utf8(g->icon));
    lv_obj_align(g->sign, LV_ALIGN_BOTTOM_MID, 0, -30);
    g->shown = -1;
    g->dragging = false;
    gauge_update(g);
}
