/* Icon Material Design Icons (font cắt gọn fonts/mdi-subset.ttf, Apache 2.0).
 * Danh sách: tools/icons.txt; tạo lại bằng tools/make-icons.py. */
#ifndef ICONS_H
#define ICONS_H
#include "lvgl.h"
const char *icon_utf8(const char *name);   /* NULL nếu không có */
lv_font_t *icon_font(int px);              /* font icon theo cỡ (tạo một lần, dùng lại) */
int icon_count(void);                      /* liệt kê (cho trang web cấu hình) */
const char *icon_name(int i);
unsigned icon_codepoint(int i);
#endif
