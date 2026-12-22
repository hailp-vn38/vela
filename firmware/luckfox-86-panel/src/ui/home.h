/* Ba màn vuốt ngang: ứng dụng, màn chính, ghim */
#ifndef HOME_H
#define HOME_H
#include <stdbool.h>

enum { PAGE_APPS, PAGE_HOME, PAGE_PINS };
void home_show(int page);                     /* trượt tới màn đó; đang ở màn khác thì mở */
bool home_main(void);                         /* đang ở đúng màn chính */
#endif
