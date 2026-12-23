#ifndef HAL_H
#define HAL_H
#include "fingers.h"
void hal_init(void);          /* màn hình + cảm ứng/chuột */
void hal_debug_init(void);    /* bản sim: chụp màn hình theo biến môi trường; bo: không làm gì */
void hal_fingers(fingers_t *f);   /* đọc nốt các sự kiện đa điểm đang chờ; không có thì thôi */
#endif
