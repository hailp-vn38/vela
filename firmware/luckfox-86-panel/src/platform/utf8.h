#ifndef UTF8_H
#define UTF8_H
#include <stdbool.h>
#include <stddef.h>
/* Nối s vào dst (cap byte), cắt đúng ranh giới ký tự UTF-8 khi hết chỗ */
void utf8_append(char *dst, size_t cap, const char *s);
/* Chép chữ người dùng đưa: cắt như trên, ký tự điều khiển thành dấu cách. s có thể NULL. false = không có chữ nào */
bool utf8_clean(char *dst, size_t cap, const char *s);
#endif
