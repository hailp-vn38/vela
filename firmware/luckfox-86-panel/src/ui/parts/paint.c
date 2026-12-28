#include "paint.h"
#include "fonts.h"
#include <string.h>

void paint_rect(lv_layer_t *l, int x, int y, int w, int h, int radius, uint32_t color)
{
    lv_draw_rect_dsc_t d;
    lv_draw_rect_dsc_init(&d);
    d.bg_color = lv_color_hex(color);
    d.radius = radius;
    lv_area_t a = { x, y, x + w - 1, y + h - 1 };
    if (w > 0 && h > 0) lv_draw_rect(l, &d, &a);
}

void paint_disc(lv_layer_t *l, int x, int y, int r, uint32_t color) { paint_rect(l, x - r, y - r, 2 * r, 2 * r, LV_RADIUS_CIRCLE, color); }

void paint_ring(lv_layer_t *l, int x, int y, int r, int thick, uint32_t color, int opa)
{
    lv_draw_rect_dsc_t d;
    lv_draw_rect_dsc_init(&d);
    d.bg_opa = 0;
    d.border_color = lv_color_hex(color);
    d.border_opa = (lv_opa_t)(opa * 255 / 100);
    d.border_width = thick;
    d.radius = LV_RADIUS_CIRCLE;
    lv_area_t a = { x - r, y - r, x + r - 1, y + r - 1 };
    lv_draw_rect(l, &d, &a);
}

void paint_block(lv_layer_t *l, const char *t, int x, int y, int w, int px, int space, uint32_t color)
{
    lv_draw_label_dsc_t d;
    lv_draw_label_dsc_init(&d);
    d.font = fonts_make(px);
    d.color = lv_color_hex(color);
    d.text = t;
    d.text_local = 1;
    d.letter_space = space;
    lv_area_t a = { x, y, x + w - 1, y + 719 };
    lv_draw_label(l, &d, &a);
}

void paint_word_spaced(lv_layer_t *l, const char *t, int x, int baseline, int px, int space, uint32_t color)
{
    lv_font_t *f = fonts_make(px);
    paint_block(l, t, x, baseline - (f->line_height - f->base_line), 1440, px, space, color);
}

void paint_word(lv_layer_t *l, const char *t, int x, int baseline, int px, uint32_t color) { paint_word_spaced(l, t, x, baseline, px, text_space(px), color); }

int text_space(int px) { return px > 60 ? -px * 3 / 100 : 0; }
int text_width(const char *t, int px) { return lv_text_get_width(t, lv_strlen(t), fonts_make(px), 0); }

size_t text_cut(char *t, size_t n)
{
    do n--; while (n && ((unsigned char)t[n] & 0xC0) == 0x80);
    while (n && t[n - 1] == ' ') n--;
    strcpy(t + n, "...");
    return n;
}
