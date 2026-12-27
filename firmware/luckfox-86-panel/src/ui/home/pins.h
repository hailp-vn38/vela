/* Màn ghim: lưới 4x4 các chức năng người dùng chọn (pin_grid.h). Giữ lâu để bỏ bớt; ô trống có dấu cộng để thêm */
#ifndef PINS_H
#define PINS_H
#include "lvgl.h"
void pins_create(lv_obj_t *page);
void pins_update(void);
void pins_edit(void);                         /* lần dựng tới thì đang sửa */
void pin_pick(int cell);                      /* mở trang chọn mục để đặt vào ô này (pin_pick.c) */
#endif
