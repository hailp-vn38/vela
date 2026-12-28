/* Khung ảnh của màn chờ: ảnh trong album hoặc ảnh phong cảnh tải từ mạng lần lượt chạy, giờ ở góc dưới */
#ifndef PHOTO_FRAME_H
#define PHOTO_FRAME_H
#include "lvgl.h"
/* Lưu ở "saver_photos". Tải ảnh từ mạng chỉ khi người dùng chọn */
typedef enum { PHOTOS_OFF, PHOTOS_ALBUM, PHOTOS_SCENERY } photos_t;
#define PHOTOS_EVERY_MIN 10                   /* giây */
#define PHOTOS_EVERY_MAX 86400

void photo_frame_init(void);                  /* đọc cài đặt, sau scenery_init() */
void photo_frame_create(lv_obj_t *cover);
/* Gọi đều đặn lúc màn chờ đang bật. false: đang tắt, hoặc không có ảnh nào đọc được */
bool photo_frame_run(const char *now, const char *next_reminder);
void photo_frame_stop(void);                  /* ẩn và trả lại bộ nhớ */
photos_t photo_frame_source(void);            /* mặc định PHOTOS_ALBUM */
void photo_frame_set(photos_t source);
int photo_frame_every(void);                  /* mỗi ảnh đứng mấy giây, mặc định 30, lưu ở "saver_every" */
void photo_frame_set_every(int seconds);
#endif
