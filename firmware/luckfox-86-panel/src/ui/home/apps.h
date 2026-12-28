/* Màn ứng dụng: phố bên vịnh, mỗi ứng dụng một nhà, tường ghi thông tin đang có. Chưa có dữ liệu thì không có nhà */
#ifndef APPS_H
#define APPS_H
#include "lvgl.h"
void apps_create(lv_obj_t *page);
void apps_update(void);
void apps_ledge(uint32_t color);              /* màu thềm dưới dãy nhà sau, theo cảnh */

/* Ứng dụng mở được bằng cử chỉ. Số thứ tự được lưu lại (gestures.h): thêm ứng dụng thì thêm vào cuối bảng APP */
bool app_get(int i, const char **name, const char **icon);           /* false: không có, hoặc chưa mở được gì */
void app_open(int i);                         /* chưa có dữ liệu để mở thì thôi */
#endif
