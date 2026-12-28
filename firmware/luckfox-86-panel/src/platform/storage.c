#include "storage.h"
#include "log.h"
#include <errno.h>
#include <fcntl.h>
#include <ftw.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

/* Mọi thứ store_erase() xóa. DIR_KEY: các thư mục của store_dir(). KEEP: định danh của thiết bị, không phải cài đặt */
static const char *const SETTING[] = { "voice_server", "place", "pins", "pin_cells", "reminders", "todos", "volume", "brightness", "wake_word", "chime",
                                       "idle_seconds", "saver_photos", "saver_every", "slogan", "saver_day", "saver_night", "quiet_until", "quiet_nightly", "quiet_from", "quiet_to",
                                       "news_seen",
                                       "gesture_up", "gesture_down", "gesture_left", "gesture_right", "web_on", "web_pin", "web_token",
                                       "language", "text_size", "theme" };
static const char *const DIR_KEY[] = { "music", "album", "scenery" };
#define KEEP "voice_client_id"
#define COUNT(a) (sizeof(a) / sizeof(*(a)))

static bool known(const char *key)
{
    for (size_t i = 0; i < COUNT(SETTING); i++) if (!strcmp(key, SETTING[i])) return true;
    return !strcmp(key, KEEP);
}

static const char *path(const char *key)
{
    static _Thread_local char p[512];   /* luồng phiên và luồng giao diện cùng gọi */
#ifdef APP_BOARD
    snprintf(p, sizeof(p), strcmp(key, "album") && strcmp(key, "scenery") ? "/data/%s" : "/opt/%s", key);       /* /data chỉ có 256 MB */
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
    if (!known(key)) { log_line("lưu %s hỏng: khóa chưa khai báo trong storage.c", key); return false; }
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

void store_dir(const char *key, char *out, size_t cap) { snprintf(out, cap, "%s", path(key)); }

static int remove_one(const char *p, const struct stat *st, int type, struct FTW *at)
{
    (void)st; (void)type; (void)at;
    return remove(p) && errno != ENOENT ? -1 : 0;        /* tệp vừa bị bên kia xóa hoặc đổi tên: đi tiếp */
}

bool store_erase(void)
{
    bool ok = true;
    for (size_t i = 0; i < COUNT(SETTING); i++) ok &= store_remove(SETTING[i]);
    for (size_t k = 0; k < COUNT(DIR_KEY); k++) {
        for (int i = 0; i < 5 && !access(path(DIR_KEY[k]), F_OK); i++) nftw(path(DIR_KEY[k]), remove_one, 8, FTW_DEPTH | FTW_PHYS);      /* music-player đang chạy có thể vừa ghi thêm: quét lại */
        if (!access(path(DIR_KEY[k]), F_OK)) log_line("chưa xóa hết thư mục %s", DIR_KEY[k]);
    }
    return ok;
}
