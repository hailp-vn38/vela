/* Ba màn vuốt ngang, từ trái sang: ghim, màn chính, ứng dụng */
#ifndef HOME_H
#define HOME_H
#include <stdbool.h>
#include <stddef.h>
#include <time.h>

enum { PAGE_PINS, PAGE_HOME, PAGE_APPS };
void home_show(int page);                     /* trượt tới màn đó; đang ở màn khác thì mở */
bool home_main(void);                         /* đang ở đúng màn chính */
void home_day(const struct tm *tm, char *out, size_t cap);     /* "Thứ hai, 28 tháng 12" theo ngôn ngữ đang dùng */
#endif
