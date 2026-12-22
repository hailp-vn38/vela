#include "widgets.h"

lv_obj_t *lbl(lv_obj_t *p, const lv_font_t *f, lv_color_t c, int x, int y, const char *t)
{
    lv_obj_t *l = lv_label_create(p);
    lv_obj_set_style_text_font(l, f, 0);
    lv_obj_set_style_text_color(l, c, 0);
    lv_label_set_text(l, t ? t : "");
    lv_obj_set_pos(l, x, y);
    return l;
}

lv_obj_t *box(lv_obj_t *p, int w, int h, lv_color_t bg)
{
    lv_obj_t *o = lv_obj_create(p);
    lv_obj_remove_style_all(o);
    lv_obj_set_size(o, w, h);
    lv_obj_set_style_bg_opa(o, LV_OPA_COVER, 0);
    lv_obj_set_style_bg_color(o, bg, 0);
    lv_obj_set_style_radius(o, 18, 0);
    lv_obj_remove_flag(o, LV_OBJ_FLAG_SCROLLABLE);
    return o;
}

lv_obj_t *icon_btn(lv_obj_t *p, const char *icon, lv_color_t bg, lv_color_t fg, int size, lv_event_cb_t cb)
{
    lv_obj_t *b = box(p, size, size, bg);
    lv_obj_set_style_radius(b, LV_RADIUS_CIRCLE, 0);
    lv_obj_set_style_bg_color(b, lv_color_lighten(bg, 40), LV_STATE_PRESSED);
    lv_obj_add_flag(b, LV_OBJ_FLAG_CLICKABLE);
    lv_obj_center(lbl(b, icon_font(size / 2 + 6), fg, 0, 0, icon_utf8(icon)));
    if (cb) lv_obj_add_event_cb(b, cb, LV_EVENT_CLICKED, NULL);
    return b;
}

lv_obj_t *text_btn(lv_obj_t *p, const char *text, int w, lv_event_cb_t cb)
{
    lv_obj_t *b = box(p, w, 64, C_ACCENT);
    lv_obj_set_style_radius(b, 12, 0);
    lv_obj_set_style_bg_color(b, lv_color_lighten(C_ACCENT, 60), LV_STATE_PRESSED);
    lv_obj_add_flag(b, LV_OBJ_FLAG_CLICKABLE);
    lv_obj_add_event_cb(b, cb, LV_EVENT_CLICKED, NULL);
    lv_obj_center(lbl(b, FONT_BODY, lv_color_hex(0x0b1020), 0, 0, text));
    return b;
}
