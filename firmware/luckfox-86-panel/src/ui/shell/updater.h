/* Cài bản mới đã tải xong vào lúc không ai dùng panel. Chỉ gọi trên luồng LVGL */
#ifndef UPDATER_H
#define UPDATER_H
#include <stdbool.h>
void updater_init(void);
bool updater_free(void);                      /* cài lúc này được: không có phiên thoại, nhạc, chuông hay hẹn giờ nào bị mất */
void updater_tap(void);                       /* người dùng bấm: cài ngay nếu đã tải xong, không thì hỏi server */
#endif
