/* Tấm cài đặt nhanh kéo từ trên xuống, nằm trên màn đang mở. Mẫu: docs/giao-dien/vuot-xuong.html */
#ifndef QUICK_H
#define QUICK_H
#include "lvgl.h"
#include <stdbool.h>

/* Gọi mỗi lần đọc cảm ứng. true: ngón tay đang kéo tấm, thứ bên dưới không được nhận nữa */
bool quick_touch(bool down, lv_point_t p);
void quick_hide(void);                        /* cất ngay, không hiệu ứng: đổi màn hay có lớp khác che lên */
bool quick_covered(void);                     /* lớp nổi (thoại, lời nhắc, báo lỗi, màn chờ) đang che màn */
#endif
