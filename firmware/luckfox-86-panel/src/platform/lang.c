#include "lang.h"
#include "storage.h"
#include <stdatomic.h>
#include <string.h>

static atomic_int current = -1;               /* -1: chưa đọc từ đĩa */

lang_t lang_get(void)
{
    int l = current;
    if (l < 0) current = l = store_get_int("language", LANG_VI) == LANG_EN ? LANG_EN : LANG_VI;
    return (lang_t)l;
}

void lang_set(lang_t l)
{
    current = l;
    store_set_int("language", l);
}

const char *tr_n(const char *vi, long n)
{
    if (lang_get() == LANG_VI) return vi;
    for (size_t i = 0; i < LANG_EN_PHRASES; i++) {
        const phrase_t *p = &LANG_EN_PHRASE[i];
        if (!strcmp(p->vi, vi)) return n == 1 && p->one ? p->one : p->en;
    }
    return vi;
}

const char *tr(const char *vi) { return tr_n(vi, 0); }

const char *month_en(int m)
{
    static const char *const NAME[] = { "January", "February", "March", "April", "May", "June", "July",
                                        "August", "September", "October", "November", "December" };
    return NAME[m - 1];
}
