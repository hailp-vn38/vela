#ifndef KEYBOARD_H
#define KEYBOARD_H
#include "lvgl.h"
/* 720x412 ở đáy parent, nền trong suốt. Màu: phím chữ, hàng số, phím chức năng */
lv_obj_t *keyboard_create(lv_obj_t *parent, lv_obj_t *ta, lv_color_t key, lv_color_t number, lv_color_t fn);
#endif
