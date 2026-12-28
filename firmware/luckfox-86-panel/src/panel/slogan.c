#include "slogan.h"
#include "storage.h"
#include <string.h>

static char now[SLOGAN_MAX];
static bool loaded;

const char *slogan_get(void)
{
    if (!loaded) store_get_str("slogan", now, sizeof(now));
    loaded = true;
    return now;
}

const char *slogan_set(const char *text)
{
    char s[SLOGAN_MAX];
    int chars = 0;
    text += strspn(text, " \t\r\n");
    if (strlen(text) >= sizeof(s)) return "too_long";
    strcpy(s, text);
    for (char *c = s; *c; c++) {
        if ((unsigned char)*c < ' ') *c = ' ';
        chars += (*c & 0xc0) != 0x80;
    }
    if (chars > SLOGAN_CHARS) return "too_long";
    for (size_t n = strlen(s); n && s[n - 1] == ' ';) s[--n] = 0;
    if (!(s[0] ? store_set_str("slogan", s) : store_remove("slogan"))) return "unsaved";
    strcpy(now, s);
    loaded = true;
    return NULL;
}
