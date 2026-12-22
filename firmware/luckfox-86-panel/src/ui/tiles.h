/* Khu ô ở nửa dưới màn chính: nhạc, lời nhắc, hẹn giờ */
#ifndef TILES_H
#define TILES_H
#include "lvgl.h"
#include <stdbool.h>
void tiles_create(lv_obj_t *root);
void tiles_destroy(void);
bool tiles_update(void);                      /* dựng lại khi dữ liệu đổi; false = không có ô nào */
void tiles_show(bool on);
#endif
