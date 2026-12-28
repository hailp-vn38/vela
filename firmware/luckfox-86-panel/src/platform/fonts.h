/* Thang chữ tiếng Việt (Montserrat Medium TTF nhúng, render bằng tiny_ttf).
 * Màn 720x720 nhìn từ ~50 cm: KHÔNG dùng chữ nhỏ hơn FONT_SMALL (20 px; riêng mức TEXT_SMALL còn 18).
 * Ký hiệu LV_SYMBOL_* tự lấy từ font Montserrat dựng sẵn cỡ gần nhất qua fallback. */
#ifndef FONTS_H
#define FONTS_H
#include "lvgl.h"
extern lv_font_t *FONT_SMALL;   /* 20 px: nhãn phụ, chú thích, mô tả */
extern lv_font_t *FONT_BODY;    /* 24 px: chữ thường, nút */
extern lv_font_t *FONT_TITLE;   /* 30 px: tiêu đề, giá trị phụ, giờ */
void fonts_init(void);
/* Font cỡ tùy ý, mỗi cỡ chỉ tạo một lần. px là cỡ ở mức TEXT_NORMAL: mức khác thì được font nhỏ hoặc to hơn, trừ chữ trên 60 px */
lv_font_t *fonts_make(int px);
lv_font_t *fonts_exact(int px);               /* đúng px, cho chỗ tự chọn cỡ vừa khung */

/* Cỡ chữ của cả panel, lưu ở "text_size" bằng số thứ tự này: đừng đổi chỗ */
typedef enum { TEXT_NORMAL, TEXT_LARGE, TEXT_LARGEST, TEXT_SMALL, TEXT_SIZES } text_size_t;
text_size_t text_size(void);
void text_size_set(text_size_t s);            /* màn đang mở phải tự dựng lại: screen_reload() */
int fonts_px(const lv_font_t *f);              /* cỡ của font lấy từ fonts_make(), fonts_exact() */
int text_px(int px);                          /* cỡ thật của fonts_make(px) */
#endif
