/* Các hẹn giờ đang đếm. Đếm theo đồng hồ chạy đều nên NTP chỉnh giờ không làm lệch. Chỉ gọi trên luồng LVGL.
 * Reo khi hết giờ: alert.c */
#ifndef COUNTDOWN_H
#define COUNTDOWN_H
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#define COUNTDOWNS 3
#define COUNTDOWN_MAX (3 * 3600)

typedef struct {
    bool on;
    int id;                                   /* mỗi lần hẹn một số, không dùng lại */
    int total;                                /* giây, tính cả phần đã thêm bớt */
    int64_t end, held;                        /* mili giây; held: phần còn lại lúc tạm dừng, 0 = đang chạy */
    char text[64];
} countdown_t;
extern const countdown_t *const countdown;    /* COUNTDOWNS chỗ, chỉ đọc */

int countdown_start(int seconds, const char *text);          /* trả về chỗ được xếp vào; -1 = đã đủ */
void countdown_set(int i, int seconds);                      /* đổi phần còn lại */
void countdown_hold(int i);                                  /* tạm dừng, hoặc chạy tiếp */
void countdown_cancel(int i);                                /* total và text vẫn đọc được tới lần hẹn sau */
void countdown_pass(int i, int seconds);                     /* coi như đã trôi thêm từng này giây; cho test và demo */
int countdown_left(int i);                                   /* giây, làm tròn lên */
int countdown_count(void);
int countdown_next(void);                                    /* cái sắp reo nhất; không cái nào chạy thì cái đang dừng; -1 = không có */
void countdown_text(int i, char *out, size_t cap);           /* "07:52", "1:23:45"; rỗng nếu i < 0 */
void countdown_name(int i, char *out, size_t cap);           /* "Luộc trứng", thêm "+1" nếu còn cái khác; rỗng nếu i < 0 */
#endif
