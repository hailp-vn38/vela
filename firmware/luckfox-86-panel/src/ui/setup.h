/* Thiết lập ban đầu: Xin chào → Wi-Fi → Server → Mã đăng ký → Xong. Màn Wi-Fi và Server dùng chung với Cài đặt.
 * Kèm các mảnh giao diện chung của những màn này. */
#ifndef SETUP_H
#define SETUP_H
#include "lvgl.h"
#include <stdbool.h>
#include <stddef.h>

bool setup_needed(void);                      /* chưa đặt địa chỉ server, và không phải chế độ demo */
bool setup_running(void);                     /* đang đi theo thứ tự thiết lập, chưa tới màn Xong */

#define SETUP_INK lv_color_hex(0xfff3e2)
#define SETUP_RED lv_color_hex(0xc23a3f)

/* Ảnh PNG nhúng; tự giải phóng khi object bị xóa. alpha: ảnh có phần trong suốt */
lv_obj_t *setup_picture(lv_obj_t *p, const unsigned char *png, size_t size, bool alpha);
/* Ảnh nền phủ kín root (assets/nen/tl-*.png); tự giải phóng khi object bị xóa */
void setup_backdrop(lv_obj_t *root, const unsigned char *png, size_t size);
lv_obj_t *setup_title(lv_obj_t *root, int px, int x, int baseline, const char *text);
lv_obj_t *setup_text(lv_obj_t *root, int x, int baseline, const char *text);   /* 30 px, dòng cách nhau 36 px */
lv_obj_t *setup_button(lv_obj_t *root, int x, int y, int w, int h, lv_color_t bg, lv_event_cb_t cb);
/* header_btn màu kem, cho nút nằm thẳng trên ảnh nền */
lv_obj_t *setup_header_btn(lv_obj_t *root, int x, int y, const char *icon, lv_event_cb_t cb);
lv_obj_t *setup_input(lv_obj_t *root, int y, int w, int h, int px, bool bad);
/* Chờ kết nối: tên lớn, và con thuyền chạy ngang mặt biển */
void setup_sail(lv_obj_t *root, const unsigned char *png, size_t size, uint32_t boat, uint32_t foam, const char *name, const char *doing);
#endif
