#include "widgets.h"
#include "screens.h"
#include "voice.h"
#include <math.h>

lv_obj_t *lbl(lv_obj_t *p, const lv_font_t *f, lv_color_t c, int x, int y, const char *t)
{
    lv_obj_t *l = lv_label_create(p);
    lv_obj_set_style_text_font(l, f, 0);
    lv_obj_set_style_text_color(l, c, 0);
    lv_label_set_text(l, t ? t : "");
    lv_obj_set_pos(l, x, y);
    return l;
}

lv_obj_t *text_at(lv_obj_t *p, const lv_font_t *f, lv_color_t c, int x, int baseline, const char *t)
{
    return lbl(p, f, c, x, baseline - (f->line_height - f->base_line), t);
}

void use_font(lv_obj_t *l, const lv_font_t *f)
{
    const lv_font_t *old = lv_obj_get_style_text_font(l, 0);
    lv_align_t align = lv_obj_get_style_align(l, 0);
    if (f == old) return;
    lv_obj_set_style_text_font(l, f, 0);
    if (align == LV_ALIGN_DEFAULT || align == LV_ALIGN_TOP_LEFT || align == LV_ALIGN_TOP_MID || align == LV_ALIGN_TOP_RIGHT)
        lv_obj_set_y(l, lv_obj_get_style_y(l, 0) + (old->line_height - old->base_line) - (f->line_height - f->base_line));
    if (lv_obj_get_style_height(l, 0) == old->line_height) lv_obj_set_height(l, f->line_height);
}

lv_obj_t *squeeze(lv_obj_t *l, int w)
{
    lv_point_t need;
    int px = fonts_px(lv_obj_get_style_text_font(l, 0)), least = px;
    while (least > 1 && text_px(least) > px) least--;
    lv_label_long_mode_t mode = lv_label_get_long_mode(l);
    lv_label_set_long_mode(l, LV_LABEL_LONG_CLIP);           /* bỏ dấu ba chấm đã chèn vào chữ, kẻo đo nhầm */
    for (;; px--) {
        lv_text_get_size(&need, lv_label_get_text(l), fonts_exact(px), lv_obj_get_style_text_letter_space(l, 0), 0, LV_COORD_MAX, LV_TEXT_FLAG_NONE);
        if (need.x <= w || px <= least) break;
    }
    use_font(l, fonts_exact(px));
    lv_label_set_long_mode(l, mode);
    return l;
}

lv_obj_t *fit_text(lv_obj_t *p, int px, lv_color_t c, int x, int y, int w, int h, const char *t)
{
    static const int SIZE[] = { 150, 96, 72, 56, 40 };
    int i = 0, gap, space;
    lv_font_t *f;
    lv_point_t need;
    while (SIZE[i] > px) i++;
    for (;; i++) {
        f = fonts_exact(SIZE[i]);
        gap = SIZE[i] * 108 / 100 - f->line_height;
        space = -SIZE[i] * 3 / 100;
        lv_text_get_size(&need, t, f, space, gap, w, LV_TEXT_FLAG_NONE);
        if (need.y + gap <= h || i == 4) break;           /* gap âm: dòng của font cao hơn bước dòng muốn có */
    }
    lv_obj_t *l = text_at(p, f, c, x, y + SIZE[i] * 90 / 100, t);
    lv_obj_set_style_text_letter_space(l, space, 0);
    lv_obj_set_style_text_line_space(l, gap, 0);
    lv_label_set_long_mode(l, LV_LABEL_LONG_DOT);
    lv_obj_set_size(l, w, LV_MIN(need.y, h - gap));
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

void set_text(lv_obj_t *l, const char *t)
{
    if (l && lv_strcmp(lv_label_get_text(l), t)) lv_label_set_text(l, t);
}

void show(lv_obj_t *o, bool on)
{
    if (on == !lv_obj_has_flag(o, LV_OBJ_FLAG_HIDDEN)) return;
    if (on) lv_obj_remove_flag(o, LV_OBJ_FLAG_HIDDEN);
    else lv_obj_add_flag(o, LV_OBJ_FLAG_HIDDEN);
}

bool finger_down(void)
{
    for (lv_indev_t *i = lv_indev_get_next(NULL); i; i = lv_indev_get_next(i))
        if (lv_indev_get_state(i) == LV_INDEV_STATE_PRESSED) return true;
    return false;
}

lv_anim_t *animate(lv_obj_t *o, lv_anim_exec_xcb_t cb, int32_t from, int32_t to, uint32_t ms)
{
    lv_anim_t a;
    lv_anim_init(&a);
    lv_anim_set_var(&a, o);
    lv_anim_set_exec_cb(&a, cb);
    lv_anim_set_values(&a, from, to);
    lv_anim_set_duration(&a, ms);
    return lv_anim_start(&a);
}

void set_opa(void *o, int32_t v) { lv_obj_set_style_bg_opa(o, (lv_opa_t)v, 0); }

lv_obj_t *ink(lv_obj_t *l)
{
    lv_obj_remove_local_style_prop(l, LV_STYLE_TEXT_COLOR, 0);
    return l;
}

lv_obj_t *header_btn(lv_obj_t *p, int x, int y, const char *icon, lv_event_cb_t cb)
{
    lv_obj_t *b = lv_obj_create(p);
    lv_obj_remove_style_all(b);
    lv_obj_set_size(b, 84, 84);
    lv_obj_set_pos(b, x, y);
    lv_obj_remove_flag(b, LV_OBJ_FLAG_SCROLLABLE);
    lv_obj_set_style_opa(b, LV_OPA_50, LV_STATE_PRESSED);
    lv_obj_add_event_cb(b, cb, LV_EVENT_CLICKED, NULL);
    lv_obj_center(ink(lbl(b, icon_font(42), C_TEXT, 0, 0, icon_utf8(icon))));
    return b;
}

static void call(lv_event_t *e) { (void)e; talk_call(); }

lv_obj_t *wake_mic(lv_obj_t *p, int x)
{
    lv_obj_t *b = header_btn(p, x, 0, "microphone", call);
    wake_mic_update(b);
    return b;
}

bool wake_mic_update(lv_obj_t *b)
{
    bool on = voice_tap_only();
    if (on == lv_obj_has_flag(b, LV_OBJ_FLAG_HIDDEN)) {
        if (on) lv_obj_remove_flag(b, LV_OBJ_FLAG_HIDDEN);
        else lv_obj_add_flag(b, LV_OBJ_FLAG_HIDDEN);
    }
    return on;
}

const lv_image_dsc_t *wave_strip(void)
{
    static uint8_t px[WAVE_W * WAVE_H];
    static const lv_image_dsc_t strip = { .header = { .magic = LV_IMAGE_HEADER_MAGIC, .cf = LV_COLOR_FORMAT_A8, .w = WAVE_W, .h = WAVE_H, .stride = WAVE_W },
                                          .data_size = sizeof(px), .data = px };
    if (px[sizeof(px) - 1]) return &strip;    /* dòng cuối gần như đặc: đã vẽ rồi */
    for (int x = 0; x < WAVE_W; x++) {
        float y = WAVE_H / 2.0f - 2.5f * sinf(((float)x + 0.5f) * 6.2832f / 60);
        for (int r = 0; r < WAVE_H; r++) px[r * WAVE_W + x] = (uint8_t)(LV_CLAMP(0.0f, (float)(r + 1) - y, 1.0f) * 255);
    }
    return &strip;
}

void draw_part(lv_event_t *e, lv_color_t color, lv_opa_t opa, int radius, const lv_area_t *part)
{
    lv_layer_t *layer = lv_event_get_layer(e);
    lv_area_t a, old = layer->_clip_area;
    lv_area_t clip = { LV_MAX(part->x1, old.x1), LV_MAX(part->y1, old.y1), LV_MIN(part->x2, old.x2), LV_MIN(part->y2, old.y2) };
    if (clip.x1 > clip.x2 || clip.y1 > clip.y2) return;
    lv_draw_rect_dsc_t d;
    lv_draw_rect_dsc_init(&d);
    d.bg_color = color;
    d.bg_opa = opa;
    d.radius = radius;
    lv_obj_get_coords(lv_event_get_target_obj(e), &a);
    layer->_clip_area = clip;
    lv_draw_rect(layer, &d, &a);
    layer->_clip_area = old;
}
