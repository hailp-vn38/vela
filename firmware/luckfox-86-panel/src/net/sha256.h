#ifndef SHA256_H
#define SHA256_H
#include <stddef.h>
#include <stdint.h>
typedef struct { uint32_t h[8]; uint64_t bytes; uint8_t block[64]; } sha256_t;
void sha256_init(sha256_t *s);
void sha256_add(sha256_t *s, const void *data, size_t n);
void sha256_hex(sha256_t *s, char out[65]);   /* kết thúc; muốn dùng tiếp thì init lại */
#endif
