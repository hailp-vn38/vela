/* Màn ghim: lưới 4x4 các chức năng người dùng chọn; giữ lâu mở trang chọn (screen_pick). Lưu ở khóa "pins", bit i = mục i */
#ifndef PINS_H
#define PINS_H
#include "lvgl.h"
#include <stdbool.h>
#include <stddef.h>
void pins_create(lv_obj_t *page);
void pins_update(void);
bool pins_has_timer(void);                    /* có ghim ô hẹn nhanh */
void countdown_text(char *out, size_t cap);   /* "07:52"; rỗng nếu không hẹn giờ */
#endif
