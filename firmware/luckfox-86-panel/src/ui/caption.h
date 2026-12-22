/* Phụ đề một dòng: chữ hiện dần từ trái sang phải, gần đầy khung thì cả dòng trôi sang trái với tốc độ đều */
#ifndef CAPTION_H
#define CAPTION_H
#include "lvgl.h"
#define CAPTION_W 600
#define CAPTION_H_PX 42
lv_obj_t *caption_create(lv_obj_t *parent, int x, int y, lv_color_t color);
void caption_clear(void);
void caption_set(const char *text);           /* text dài thêm thì chạy tiếp, không chạy lại từ đầu */
void caption_step(void);                      /* gọi mỗi khung hình trong lúc đọc */
#endif
