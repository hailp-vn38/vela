/* Lời bản tin buổi sáng: ngày, thời tiết, việc hôm nay. Không gọi LVGL */
#ifndef BRIEFING_H
#define BRIEFING_H
#include "weather.h"
#include <stdbool.h>
#include <stddef.h>
#include <time.h>

#define BRIEFING_WORK 3                       /* số việc nêu tên */

bool briefing_hour(time_t now);               /* 4 đến 11 giờ: tắt báo thức lúc này thì có bản tin */
int briefing_work(time_t now, int out[BRIEFING_WORK]);       /* số lời nhắc còn lại hôm nay; out: vị trí các cái đầu trong reminder[] */
void briefing_day(time_t now, char *date, size_t date_cap, char *lunar, size_t lunar_cap);       /* "Thứ tư, 23/12", "Rằm tháng Mười một âm lịch" kèm ngày lễ */
/* Lời để đọc. w, place NULL: chưa có dự báo; hour: chỉ số giờ hiện tại trong w */
void briefing_text(time_t now, const char *place, const wx_t *w, int hour, char *out, size_t cap);
#endif
