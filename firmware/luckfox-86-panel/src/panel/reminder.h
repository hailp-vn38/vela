/* Các lời nhắc của panel, cái gần nhất đứng đầu. Chỉ gọi trên luồng LVGL. Đặt bằng giọng nói (device_tools.c) hoặc trang web (web_action.c), lưu ở khóa "reminders",
 * reo khi đến giờ (alert.c); không cần server. Cái đang reo vẫn nằm trong danh sách và trong file tới khi được tắt, nên mất điện thì bật lại reo tiếp. */
#ifndef REMINDER_H
#define REMINDER_H
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <time.h>

#define REMINDERS 16
#define REMINDER_TEXT 128

typedef struct {
    int id;                                   /* không đổi khi đổi thứ tự */
    time_t at;                                /* lần nhắc tới; lùi thì chỉ đổi số này */
    int days, clock;                          /* lặp lại: bit 0 là thứ hai, 0 = nhắc một lần; clock: giờ lặp, tính bằng phút trong ngày */
    bool ringing;                             /* đang reo hoặc đã reo mà chưa ai tắt; không lưu */
    bool wake;                                /* báo thức: nhạc to dần, tắt thì có bản tin sáng (alarm.h, briefing.h) */
    uint32_t gone;                            /* lúc vừa bỏ, còn hoàn tác được; 0 = còn hiệu lực. Đặt bằng reminder_hide() */
    char text[REMINDER_TEXT];
} reminder_t;
extern const reminder_t *const reminder;      /* reminder_count cái, chỉ đọc */
extern int reminder_count, reminder_rev;      /* rev tăng khi thêm, bớt hay đổi thứ tự */
extern bool reminder_saved;                   /* lần đổi gần nhất đã ghi được ra file */
#define EVERY_DAY 127

void reminder_load(void);                     /* đọc file; chưa gọi thì không ghi gì (chế độ demo) */
/* Trả về vị trí; -1 = đã đủ, -2 = không ghi được ra file nên không thêm */
int reminder_add(time_t at, int days, bool wake, const char *text);
bool reminder_cancel(int i);                  /* người dùng bỏ. false: không ghi được ra file nên vẫn còn, kẻo khởi động lại thì nó hiện về */
int reminder_put(int i, reminder_t r);        /* thay cái thứ i; trả về vị trí mới */
int reminder_find(int id);                    /* -1 = không còn */
time_t reminder_after(const reminder_t *r, time_t t);        /* lần lặp đầu tiên sau t; chỉ cho lời nhắc lặp lại */
int reminder_skip(int i);                     /* bỏ lần tới của lời nhắc lặp lại; trả về vị trí mới */
bool reminder_due(int i, time_t now);         /* phải reo lúc này: đánh dấu đang reo. Lỡ nhiều lần thì chỉ reo lần gần nhất */
void reminder_done(int id);                   /* đã tắt chuông: xóa, hoặc hẹn lần lặp sau */
void reminder_snooze(int id, int seconds);    /* đang reo: nhắc lại sau từng này giây */
void reminder_remove(int i);                  /* bỏ hẳn, kể cả khi không ghi được */
void reminder_hide(int i, uint32_t gone);     /* bỏ nhưng còn hoàn tác được: xem gone. Không lưu; hết hạn thì người gọi reminder_remove() */
int reminder_postpone(int i, int seconds);                   /* trả về vị trí mới */
const reminder_t *reminder_next(void);                       /* gần nhất chưa reo, chưa bỏ; NULL = không có */
bool reminder_night(int hour);                               /* đêm thì các màn lời nhắc dùng nền đen */

/* Giờ nhắc một lần: lúc clock (phút trong ngày) của ngày day (lunar.h); day = 0 là lần tới gặp giờ đó, hôm nay hoặc mai.
 * 0 = đã qua, -1 = sau năm 2037: time_t trên bo có 32 bit */
time_t reminder_at(int day, int clock, time_t now);
int reminder_parse_clock(const char *s);      /* "07:30" → phút trong ngày; -1 = sai */

/* Chữ hiện trên màn, tính theo giờ now */
void reminder_clock(time_t at, char *out, size_t cap);              /* "18:00" */
void reminder_day(time_t at, time_t now, char *out, size_t cap);    /* hôm nay thì rỗng; "Mai", "T6 25/12", "29/12" */
void reminder_when(time_t at, time_t now, char *out, size_t cap);   /* một dòng ngắn: "18:00", "Mai 07:00", "T6 25/12" */
void reminder_left(time_t at, time_t now, char *out, size_t cap);   /* "còn 47 phút"; từ 10 giờ trở lên thì rỗng */
void reminder_repeat(int days, char *out, size_t cap);              /* "hằng ngày", "T2 đến T6", "trừ CN", "T2 T4"; một lần thì rỗng */
#endif
