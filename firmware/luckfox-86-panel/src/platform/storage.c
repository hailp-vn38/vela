#include "storage.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static const char *path(const char *key)
{
    static _Thread_local char p[512];   /* luồng phiên và luồng giao diện cùng gọi */
#ifdef APP_BOARD
    snprintf(p, sizeof(p), "/data/%s", key);
#else
    snprintf(p, sizeof(p), "%s/.vela_%s", getenv("HOME") ? getenv("HOME") : ".", key);
#endif
    return p;
}

int store_get_int(const char *key, int def)
{
    FILE *f = fopen(path(key), "r");
    if (!f) return def;
    int v;
    if (fscanf(f, "%d", &v) != 1) v = def;
    fclose(f);
    return v;
}

void store_set_int(const char *key, int val)
{
    FILE *f = fopen(path(key), "w");
    if (!f) return;
    fprintf(f, "%d\n", val);
    fflush(f);
    fsync(fileno(f));
    fclose(f);
}

void store_get_str(const char *key, char *out, size_t cap)
{
    out[0] = 0;
    FILE *f = fopen(path(key), "r");
    if (!f) return;
    if (!fgets(out, (int)cap, f)) out[0] = 0;
    out[strcspn(out, "\r\n")] = 0;
    fclose(f);
}

void store_set_str(const char *key, const char *val)
{
    FILE *f = fopen(path(key), "w");
    if (!f) return;
    fprintf(f, "%s\n", val);
    fflush(f);
    fsync(fileno(f));
    fclose(f);
}
