/* Câu tự đặt hiện ở màn chờ. Chỉ luồng giao diện gọi */
#ifndef SLOGAN_H
#define SLOGAN_H
#include <stdbool.h>

#define SLOGAN_CHARS 60
#define SLOGAN_MAX (SLOGAN_CHARS * 4 + 1)

const char *slogan_get(void);                 /* rỗng: không hiện */
/* Bỏ dấu cách thừa ở hai đầu; ký tự điều khiển thành dấu cách. NULL = được, không thì mã lỗi như web_action() */
const char *slogan_set(const char *text);
#endif
