/* Vuốt 2 ngón theo bốn hướng để mở ứng dụng. Ứng dụng là số thứ tự trong apps.h, lưu ở khóa "gesture_*" */
#ifndef GESTURES_H
#define GESTURES_H
#include "fingers.h"
void gestures_init(void);                     /* gọi sau hal_init() */
int  gesture_app(int swipe);                  /* -1: hướng này để trống */
void gesture_set(int swipe, int app);
#endif
