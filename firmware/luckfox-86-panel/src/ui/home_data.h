/* Dữ liệu cho màn chính. Phần chưa có nguồn thì để trống và màn chính tự ẩn nó.
 * Chỉ đọc/ghi trên luồng LVGL. Hiện chỉ có dữ liệu mẫu của chế độ demo (demo.c). */
#ifndef HOME_DATA_H
#define HOME_DATA_H
#include "scene.h"
#include <time.h>

typedef struct {
    struct { bool on; int temp; sky_t sky; char text[32]; } weather;
    struct { bool on; int temp; sky_t sky; char day[32], text[64]; } forecast;   /* câu trả lời thời tiết đang hiện (answer.c) */
    struct { bool on; char title[64], artist[64]; uint32_t color, accent; time_t start; int length; time_t paused; } music;   /* length: giây; paused: lúc tạm dừng, 0 = đang phát */
    struct { bool on; int count; } news;
    struct { bool on; char at[8], text[64]; } reminder;             /* chỉ lời nhắc gần nhất */
    struct { bool on; time_t end; int total; char text[64]; } countdown;
} home_data_t;

extern home_data_t home_data;
#endif
