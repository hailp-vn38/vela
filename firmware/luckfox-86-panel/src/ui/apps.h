/* Màn ứng dụng: phố bên vịnh, mỗi ứng dụng một nhà, tường ghi thông tin đang có. Chưa có dữ liệu thì không có nhà */
#ifndef APPS_H
#define APPS_H
#include "lvgl.h"
void apps_create(lv_obj_t *page);
void apps_update(void);
#endif
