/* Dữ liệu cho màn chính. Phần chưa có nguồn thì để trống và màn chính tự ẩn nó.
 * Chỉ đọc/ghi trên luồng LVGL. Thời tiết do forecast.c điền; nhạc do music_data.c; tin tức do news_parts.c. Hẹn giờ ở countdown.h, lời nhắc ở reminder.h. */
#ifndef HOME_DATA_H
#define HOME_DATA_H
#include "scene.h"
#include <time.h>

typedef struct {
    struct { bool on; int temp; sky_t sky; char text[32]; } weather;
    struct { bool on; int temp; sky_t sky; char day[32], text[64]; } forecast;   /* câu trả lời thời tiết đang hiện (answer.c) */
    struct { bool on; char title[64], artist[64]; uint32_t color, accent; time_t start; int length; time_t paused;
             bool shuffle, repeat; } music;           /* length: giây; paused: lúc tạm dừng, 0 = đang phát; repeat: lặp một bài */
    struct { bool on; char text[32]; } news;                    /* text: dòng nhỏ trên nhà Tin tức */
} home_data_t;

/* Lệnh điều khiển nhạc từ các nút */
typedef enum { MUSIC_PAUSE, MUSIC_NEXT, MUSIC_PREV, MUSIC_SHUFFLE, MUSIC_REPEAT, MUSIC_SEEK } music_cmd_t;
int music_played(void);                       /* đã phát bao nhiêu giây */
int music_played_ms(void);                    /* như trên, tính bằng mili giây, tăng đều để chạy hình */
void music_seek_ms(int ms);
void music_command(music_cmd_t cmd, int at);  /* at: giây, cho MUSIC_SEEK */
void music_sync(void);                        /* chép trạng thái của player.h vào home_data ngay, không đợi nhịp */
void music_init(void);
/* Nhãn đĩa: ảnh bìa, chưa có bìa thì hai màu của bài; tự xoay khi đang phát. img là đĩa vẽ bằng disc_render() với nguồn là
 * lv_image_dsc_t, tâm nhãn (cx,cy), bán kính r, độ sáng pct %. Vẽ lại đĩa thì gọi music_label_draw() */
void music_label(lv_obj_t *img, int cx, int cy, int r, int pct);
void music_label_draw(lv_obj_t *img);

extern home_data_t home_data;
#endif
