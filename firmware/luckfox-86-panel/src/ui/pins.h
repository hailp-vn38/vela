/* Màn ghim: lưới 4x4 các chức năng người dùng chọn; giữ lâu mở trang chọn (screen_pick). Lưu ở khóa "pins", bit i = mục i */
#ifndef PINS_H
#define PINS_H
#include "lvgl.h"
void pins_create(lv_obj_t *page);
void pins_update(void);
#endif
