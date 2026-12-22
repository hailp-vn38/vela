#include "storage.h"
#include "log.h"
#include <errno.h>
#include <fcntl.h>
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

bool store_set_int(const char *key, int val)
{
    char s[16];
    snprintf(s, sizeof(s), "%d", val);
    return store_set_str(key, s);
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

/* Ghi ra file tạm rồi đổi tên: lúc nào cũng có trọn bản cũ hoặc trọn bản mới */
bool store_set_str(const char *key, const char *val)
{
    const char *to = path(key);
    char tmp[520];
    snprintf(tmp, sizeof(tmp), "%s.tmp", to);
    FILE *f = fopen(tmp, "w");
    bool ok = f && fprintf(f, "%s\n", val) > 0 && !fflush(f) && !fsync(fileno(f));
    if (f && fclose(f)) ok = false;
    if (!ok || rename(tmp, to)) {
        log_line("lưu %s hỏng: %s", key, strerror(errno));
        unlink(tmp);
        return false;
    }
    *strrchr(tmp, '/') = 0;                   /* việc đổi tên cũng phải xuống đĩa */
    int dir = open(tmp, O_RDONLY | O_CLOEXEC);
    if (dir >= 0) { fsync(dir); close(dir); }
    return true;
}

bool store_remove(const char *key)
{
    if (!unlink(path(key)) || errno == ENOENT) return true;
    log_line("xóa %s hỏng: %s", key, strerror(errno));
    return false;
}
