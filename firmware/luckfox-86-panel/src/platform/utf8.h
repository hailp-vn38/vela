#ifndef UTF8_H
#define UTF8_H
#include <stddef.h>
/* Nối s vào dst (cap byte), cắt đúng ranh giới ký tự UTF-8 khi hết chỗ */
void utf8_append(char *dst, size_t cap, const char *s);
#endif
