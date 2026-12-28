/* Nút hai nửa "VI | EN" đổi ngôn ngữ giao diện, có ở đầu hai màn cài đặt và màn Xin chào */
#ifndef LANG_SWITCH_H
#define LANG_SWITCH_H
#include "lvgl.h"

#define LANG_SWITCH_W 152
/* Chạm thì đổi ngôn ngữ, lưu lại rồi dựng lại màn đang mở */
void lang_switch(lv_obj_t *p, int x, int y);
#endif
