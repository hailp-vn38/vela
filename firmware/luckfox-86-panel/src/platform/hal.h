#ifndef HAL_H
#define HAL_H
#include "fingers.h"
void hal_init(void);          /* màn hình + cảm ứng/chuột */
/* Bản sim: chụp màn hình theo biến môi trường, và báo phím vừa nhấn ('1'..'9', 'r', 'd', 't', 'l'). Bo: không làm gì */
void hal_debug_init(void (*on_key)(char key));
void hal_fingers(fingers_t *f);   /* đọc nốt các sự kiện đa điểm đang chờ; không có thì thôi */
#endif
