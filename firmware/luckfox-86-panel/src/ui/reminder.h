/* Các lời nhắc sắp tới, cái gần nhất đứng đầu. Chỉ gọi trên luồng LVGL. Mới có dữ liệu demo: server chưa gửi nội dung lời nhắc.
 * Reo khi đến giờ: alert.c */
#ifndef REMINDER_H
#define REMINDER_H
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <time.h>

#define REMINDERS 16
#define REMINDER_TEXT 128

typedef struct {
    time_t at;
    uint32_t gone;                            /* lúc vừa bỏ, còn hoàn tác được; 0 = còn hiệu lực. Do reminder_screen.c đặt */
    char text[REMINDER_TEXT];
} reminder_t;
extern reminder_t reminder[REMINDERS];
extern int reminder_count, reminder_rev;      /* rev tăng khi thêm, bớt hay đổi thứ tự */

int reminder_add(time_t at, const char *text);               /* trả về vị trí; -1 = đã đủ */
void reminder_remove(int i);
int reminder_postpone(int i, int seconds);                   /* trả về vị trí mới */
const reminder_t *reminder_next(void);                       /* gần nhất còn hiệu lực; NULL = không có */
bool reminder_night(int hour);                               /* đêm thì các màn lời nhắc dùng nền đen */

/* Chữ hiện trên màn, tính theo giờ now */
void reminder_clock(time_t at, char *out, size_t cap);              /* "18:00" */
void reminder_day(time_t at, time_t now, char *out, size_t cap);    /* hôm nay thì rỗng; "Mai", "T6 25/12", "29/12" */
void reminder_when(time_t at, time_t now, char *out, size_t cap);   /* một dòng ngắn: "18:00", "Mai 07:00", "T6 25/12" */
void reminder_left(time_t at, time_t now, char *out, size_t cap);   /* "còn 47 phút"; từ 10 giờ trở lên thì rỗng */
#endif
