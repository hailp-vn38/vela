/* Thang chữ tiếng Việt (Montserrat Medium TTF nhúng, render bằng tiny_ttf).
 * Màn 720x720 nhìn từ ~50 cm: KHÔNG dùng chữ nhỏ hơn FONT_SMALL (20 px).
 * Ký hiệu LV_SYMBOL_* tự lấy từ font Montserrat dựng sẵn cỡ gần nhất qua fallback. */
#ifndef FONTS_H
#define FONTS_H
#include "lvgl.h"
extern lv_font_t *FONT_SMALL;   /* 20 px: nhãn phụ, chú thích, mô tả */
extern lv_font_t *FONT_BODY;    /* 24 px: chữ thường, nút */
extern lv_font_t *FONT_TITLE;   /* 30 px: tiêu đề, giá trị phụ, giờ */
extern lv_font_t *FONT_BIG;     /* 40 px: số liệu chính, tiêu đề lớn */
void fonts_init(void);
/* Tạo thêm font cỡ tùy ý (ví dụ đồng hồ 130 px); ký hiệu fallback lấy cỡ 40 */
lv_font_t *fonts_make(int px);
#endif
