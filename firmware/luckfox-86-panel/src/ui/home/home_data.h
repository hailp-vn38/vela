/* Dữ liệu cho màn chính. Phần chưa có nguồn thì để trống và màn chính tự ẩn nó.
 * Chỉ đọc/ghi trên luồng LVGL. Thời tiết do forecast.c điền; tin tức do news_parts.c. Nhạc ở music_data.h, hẹn giờ ở countdown.h, lời nhắc ở reminder.h. */
#ifndef HOME_DATA_H
#define HOME_DATA_H
#include "scene.h"
#include <stdbool.h>

typedef struct {
    struct { bool on; int temp; sky_t sky; char text[32]; } weather;
    struct { bool on; int temp; sky_t sky; char day[32], text[64]; } forecast;   /* câu trả lời thời tiết đang hiện (answer.c) */
    struct { bool on; char text[32]; } news;                    /* text: dòng nhỏ trên nhà Tin tức */
} home_data_t;

extern home_data_t home_data;
#endif
