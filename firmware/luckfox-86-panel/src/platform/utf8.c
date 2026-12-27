#include "utf8.h"
#include <string.h>

void utf8_append(char *dst, size_t cap, const char *s)
{
    size_t have = strlen(dst), n = strlen(s), room = cap - have - 1;
    if (n > room) {
        n = room;
        while (n && ((unsigned char)s[n] & 0xc0) == 0x80) n--;
    }
    memcpy(dst + have, s, n);
    dst[have + n] = 0;
}
