#ifndef KEYBOARD_H
#define KEYBOARD_H
#include "lvgl.h"
lv_obj_t *keyboard_create(lv_obj_t *parent, lv_obj_t *ta);   /* 720x380 ở đáy parent */
void textarea_style(lv_obj_t *ta);            /* nền tối, con trỏ nhấp nháy màu nhấn */
#endif
