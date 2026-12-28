/* Khung ảnh của màn chờ: ảnh trong album lần lượt chạy, giờ ở góc dưới */
#ifndef PHOTO_FRAME_H
#define PHOTO_FRAME_H
#include "lvgl.h"
void photo_frame_create(lv_obj_t *cover);
/* Gọi đều đặn lúc màn chờ đang bật. false: đang tắt, hoặc không có ảnh nào đọc được */
bool photo_frame_run(const char *now, const char *next_reminder);
void photo_frame_stop(void);                  /* ẩn và trả lại bộ nhớ */
bool photo_frame_enabled(void);               /* mặc định bật, lưu ở "saver_photos" */
void photo_frame_set(bool on);
#endif
