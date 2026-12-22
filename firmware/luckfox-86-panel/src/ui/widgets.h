/* Mảnh giao diện dùng chung cho các màn */
#ifndef WIDGETS_H
#define WIDGETS_H
#include "fonts.h"
#include "icons.h"
#include "lvgl.h"
#include "theme.h"
lv_obj_t *lbl(lv_obj_t *p, const lv_font_t *f, lv_color_t c, int x, int y, const char *t);
lv_obj_t *box(lv_obj_t *p, int w, int h, lv_color_t bg);
lv_obj_t *icon_btn(lv_obj_t *p, const char *icon, lv_color_t bg, lv_color_t fg, int size, lv_event_cb_t cb);
lv_obj_t *text_btn(lv_obj_t *p, const char *text, int w, lv_event_cb_t cb);
#endif
