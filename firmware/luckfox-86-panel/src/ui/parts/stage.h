/* Mảnh giao diện của những màn có ảnh nền và nút lớn */
#ifndef STAGE_H
#define STAGE_H
#include "lvgl.h"
#include <stdbool.h>
#include <stddef.h>

#define STAGE_INK lv_color_hex(0xfff3e2)
#define STAGE_RED lv_color_hex(0xc23a3f)

/* Ảnh PNG nhúng; tự giải phóng khi object bị xóa. alpha: ảnh có phần trong suốt */
lv_obj_t *stage_picture(lv_obj_t *p, const unsigned char *png, size_t size, bool alpha);
/* Ảnh nền phủ kín root (assets/nen/tl-*.png); tự giải phóng khi object bị xóa */
void stage_backdrop(lv_obj_t *root, const unsigned char *png, size_t size);
lv_obj_t *stage_title(lv_obj_t *root, int px, int x, int baseline, const char *text);
lv_obj_t *stage_text(lv_obj_t *root, int x, int baseline, const char *text);   /* 30 px, dòng cách nhau 36 px */
lv_obj_t *stage_button(lv_obj_t *root, int x, int y, int w, int h, lv_color_t bg, lv_event_cb_t cb);
/* header_btn màu kem, cho nút nằm thẳng trên ảnh nền */
lv_obj_t *stage_header_btn(lv_obj_t *root, int x, int y, const char *icon, lv_event_cb_t cb);
lv_obj_t *stage_input(lv_obj_t *root, int y, int w, int h, int px, bool bad);
/* Chờ kết nối: tên lớn, và con thuyền chạy ngang mặt biển */
void stage_sail(lv_obj_t *root, const unsigned char *png, size_t size, uint32_t boat, uint32_t foam, const char *name, const char *doing);
#endif
