#include "slider.h"
#include "backlight.h"
#include "city.h"
#include "lang.h"
#include "speaker.h"
#include "widgets.h"
#include <stdlib.h>

#define DARK 0x1a1530
#define WIDTH 672
#define SLOP 10                               /* đi quá chừng này mới tính là kéo */

const level_t level_volume = { "Âm lượng", "volume-high", 0, speaker_volume, speaker_set_volume };
const level_t level_bright = { "Độ sáng", "brightness-6", BACKLIGHT_MIN, backlight_get, backlight_set };

static void draw_fill(lv_event_t *e)
{
    meter_t *m = lv_event_get_user_data(e);
    lv_draw_rect_dsc_t d;
    lv_area_t a;
    lv_obj_get_coords(m->obj, &a);            /* vẽ cả ô, phần thừa bị cắt theo mép của fill */
    lv_draw_rect_dsc_init(&d);
    d.bg_color = lv_color_hex(m->color);
    d.radius = 28;
    if (city_on()) d.bg_opa = LV_OPA_80;
    lv_draw_rect(lv_event_get_layer(e), &d, &a);
}

void meter_create(meter_t *m, lv_obj_t *obj, uint32_t color, lv_obj_t *(*content)(lv_obj_t *p, const void *arg, int h), const void *arg)
{
    int h = lv_obj_get_style_height(obj, 0);
    m->color = color;
    m->obj = obj;
    m->text[0] = content(obj, arg, h);
    m->fill = box(obj, 0, h, lv_color_black());
    lv_obj_set_style_bg_opa(m->fill, 0, 0);
    lv_obj_set_style_radius(m->fill, 0, 0);
    lv_obj_set_style_text_color(m->fill, lv_color_hex(DARK), 0);
    lv_obj_remove_flag(m->fill, LV_OBJ_FLAG_CLICKABLE);
    lv_obj_add_event_cb(m->fill, draw_fill, LV_EVENT_DRAW_MAIN, m);
    m->text[1] = content(m->fill, arg, h);
}

void meter_set(meter_t *m, int pct, const char *text)
{
    lv_obj_set_width(m->fill, lv_obj_get_style_width(m->obj, 0) * pct / 100);
    for (int k = 0; k < 2; k++) set_text(m->text[k], text);
}

void slider_update(slider_t *s)
{
    char t[8];
    int v = s->level->get();
    lv_snprintf(t, sizeof(t), "%d%%", v);
    meter_set(&s->meter, v, t);
}

static void slide(lv_event_t *e)
{
    slider_t *s = lv_event_get_user_data(e);
    lv_event_code_t code = lv_event_get_code(e);
    lv_point_t p;
    lv_area_t a;
    if (code != LV_EVENT_PRESSED && code != LV_EVENT_PRESSING && code != LV_EVENT_RELEASED && code != LV_EVENT_PRESS_LOST) return;
    lv_indev_get_point(lv_indev_active(), &p);
    if (code == LV_EVENT_PRESSED) { s->from = p; s->dragging = false; return; }
    int dx = abs(p.x - s->from.x);
    if (dx > SLOP && dx > abs(p.y - s->from.y)) s->dragging = true;
    if (!s->dragging && code != LV_EVENT_RELEASED) return;             /* chạm rồi nhả thì đặt tới chỗ chạm */
    lv_obj_get_coords(s->meter.obj, &a);
    s->level->set(LV_CLAMP(s->level->min, ((p.x - a.x1) * 20 + WIDTH / 2) / WIDTH * 5, 100), code != LV_EVENT_PRESSING);
    slider_update(s);
}

static lv_obj_t *content(lv_obj_t *p, const void *arg, int h)
{
    const level_t *v = arg;
    ink(lbl(p, icon_font(56), C_TEXT, 26, h / 2 - 28, icon_utf8(v->icon)));
    squeeze(ink(text_at(p, fonts_make(30), C_TEXT, 108, h / 2 + 11, tr(v->name))), 380);
    lv_obj_t *l = ink(text_at(p, fonts_make(46), C_TEXT, 504, h / 2 + 16, ""));
    lv_obj_set_width(l, 142);
    lv_obj_set_style_text_align(l, LV_TEXT_ALIGN_RIGHT, 0);
    return l;
}

void slider_create(lv_obj_t *p, slider_t *s, const level_t *level, int x, int y, int h, uint32_t bg, uint32_t color)
{
    lv_obj_t *o = box(p, WIDTH, h, lv_color_hex(bg));
    lv_obj_set_pos(o, x, y);
    lv_obj_set_style_radius(o, 28, 0);
    lv_obj_add_event_cb(o, slide, LV_EVENT_ALL, s);
    s->level = level;
    s->dragging = false;
    meter_create(&s->meter, o, color, content, level);
    slider_update(s);
}
