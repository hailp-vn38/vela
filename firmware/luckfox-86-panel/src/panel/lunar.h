/* Âm lịch Việt Nam (múi giờ 7), can chi và ngày lễ. Tính tại chỗ, không cần mạng; đúng trong khoảng 1901-2099.
 * Ngày là số ngày Julius: cộng trừ thẳng được, chia 7 dư 0 là thứ hai. */
#ifndef LUNAR_H
#define LUNAR_H
#include <stdbool.h>
#include <stddef.h>

typedef struct { int d, m, y; bool leap; } date_t;                 /* leap: tháng nhuận, chỉ có ở ngày âm */
int day_number(int y, int m, int d);
date_t day_solar(int day);
date_t day_lunar(int day);
int day_tet(int day);                         /* mùng 1 Tết đầu tiên sau day */

const char *lunar_month(int m);               /* "Giêng" ... "Chạp" */
void lunar_year_name(int y, char *out, size_t cap);                /* "Bính Ngọ" */
void lunar_day_name(int day, char *out, size_t cap);

typedef enum { DAY_PLAIN, DAY_MOON, DAY_EVENT, DAY_OFF } day_kind_t;    /* MOON: rằm, mùng một thường; OFF: lễ được nghỉ */
day_kind_t day_event(int day, char *out, size_t cap);
/* Dòng nhắc: lễ của chính ngày đó (trả true), không có thì điều sắp tới */
bool day_note(int day, int today, char *out, size_t cap);
#endif
