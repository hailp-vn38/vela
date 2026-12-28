#include "scenery.h"
#include "album.h"
#include "log.h"
#include "player.h"
#include "storage.h"
#include <dirent.h>
#include <errno.h>
#include <pthread.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

#ifndef SCENERY_EVERY_S
#define SCENERY_EVERY_S 7200                  /* cả bộ mới sau một ngày */
#define SCENERY_RETRY_S 30                    /* hỏng nữa thì chờ gấp đôi, tối đa 16 lần */
#endif
#define COUNT ((int)(sizeof(PICTURE) / sizeof(*PICTURE)))
#define MIX 37                                /* số nguyên tố, COUNT không chia hết cho nó: đi hết danh sách rồi mới lặp, ảnh kề nhau không cùng loại */

/* Đã xem và chọn tay: có màu, cắt vuông vẫn đẹp, không có chân dung hay nhãn hiệu */
static const short PICTURE[] = {
    10, 11, 12, 13, 14, 15, 16, 17, 18, 27, 28, 29, 37, 38, 46, 49, 50, 53, 54, 58, 59, 62, 66, 70, 74, 77, 82, 83, 84, 85, 92, 93, 95, 100,
    106, 107, 108, 109, 110, 112, 116, 118, 120, 122, 124, 128, 1000, 1002, 1003, 1015, 1016, 1018, 1019, 1020, 1022, 1026, 1029, 1035, 1036, 1037,
    1038, 1039, 1040, 1041, 1042, 1043, 1044, 1045, 1049, 1050, 1051, 1052, 1053, 1055, 1056, 1057, 1061, 1063, 1064, 1067, 1069 };
_Static_assert(sizeof(PICTURE) / sizeof(*PICTURE) % MIX, "COUNT % MIX");

static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t changed = PTHREAD_COND_INITIALIZER;
static char dir[400];
static int have[SCENERY_KEEP + 1], count, last;             /* have: số thứ tự lần tải, tăng dần; last: lần gần nhất */
static int left, fails;
static bool on;
static time_t due;                            /* giờ đơn điệu: lần tải kế tiếp */

static time_t now_s(void)
{
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec;
}

void scenery_path(int id, char *out, size_t cap) { snprintf(out, cap, "%s/%d.bgr", dir, -id); }

static void insert(int n)
{
    int i = count++;
    for (; i && have[i - 1] > n; i--) have[i] = have[i - 1];
    have[i] = n;
}

static void drop_oldest(void)
{
    char path[512];
    scenery_path(-have[0], path, sizeof(path));
    unlink(path);
    memmove(have, have + 1, (size_t)--count * sizeof(*have));
}

/* ---- tải ---- */

static bool fetch(int n)
{
    char url[64], path[512];
    const char *bin = player_bin();
    struct stat st;
    int status = 0;
    snprintf(url, sizeof(url), "https://picsum.photos/id/%d/%d/%d.jpg", PICTURE[(int64_t)n * MIX % COUNT], ALBUM_SIDE, ALBUM_SIDE);
    scenery_path(-n, path, sizeof(path));
    pid_t pid = fork();
    if (pid == 0) {
        nice(10);                             /* nhường tiếng và giao diện */
        execl(bin, bin, "--picture", url, path, (char *)NULL);
        _exit(127);
    }
    while (pid > 0 && waitpid(pid, &status, 0) < 0 && errno == EINTR) {}
    if (pid > 0 && !status && !stat(path, &st) && st.st_size == ALBUM_BYTES) return true;
    unlink(path);
    return false;
}

static void *keeper(void *unused)
{
    (void)unused;
    pthread_mutex_lock(&lock);
    for (;;) {
        if (!on) { pthread_cond_wait(&changed, &lock); continue; }
        time_t wait = due - now_s();
        if (wait > 0) {
            struct timespec t;
            clock_gettime(CLOCK_REALTIME, &t);
            t.tv_sec += wait < 60 ? wait : 60;               /* giờ của panel có thể bị chỉnh trong lúc chờ */
            pthread_cond_timedwait(&changed, &lock, &t);
            continue;
        }
        int n = ++last;                       /* hỏng cũng sang ảnh sau, kẻo kẹt ở một ảnh đã bị gỡ */
        if (!left) left = 1;
        pthread_mutex_unlock(&lock);
        bool ok = fetch(n);
        pthread_mutex_lock(&lock);
        if (ok) {
            insert(n);
            if (count > SCENERY_KEEP) drop_oldest();
            left--;
            fails = 0;
            due = now_s() + (left ? 0 : SCENERY_EVERY_S);
        } else {
            if (!fails) log_line("ảnh phong cảnh: chưa tải được, sẽ thử lại");
            due = now_s() + (SCENERY_RETRY_S << (fails < 4 ? fails : 4));
            fails++;
        }
    }
    return NULL;
}

static void want_l(int n)                     /* tải ngay n ảnh */
{
    left = n;
    due = fails = 0;
    pthread_cond_signal(&changed);
}

void scenery_set(bool want)
{
    pthread_mutex_lock(&lock);
    if (want && !on) {
        if (count < SCENERY_KEEP) want_l(SCENERY_KEEP - count);
        else { left = 0; due = now_s() + SCENERY_EVERY_S; }
    }
    on = want;
    pthread_cond_signal(&changed);
    pthread_mutex_unlock(&lock);
}

bool scenery_refresh(void)
{
    pthread_mutex_lock(&lock);
    bool ok = on;
    if (ok) want_l(SCENERY_KEEP);
    pthread_mutex_unlock(&lock);
    return ok;
}

/* ---- hỏi ---- */

scenery_t scenery_get(void)
{
    pthread_mutex_lock(&lock);
    scenery_t s = { count, left, fails > 0 };
    pthread_mutex_unlock(&lock);
    return s;
}

bool scenery_has(int id)
{
    bool has = false;
    pthread_mutex_lock(&lock);
    for (int i = 0; i < count; i++) has |= have[i] == -id;
    pthread_mutex_unlock(&lock);
    return has;
}

int scenery_next(int id)
{
    int next = 0;
    pthread_mutex_lock(&lock);
    for (int i = 0; i < count; i++) if (have[i] < -id) next = have[i];
    if (!next && count) next = have[count - 1];
    pthread_mutex_unlock(&lock);
    return -next;
}

void scenery_init(void)
{
    char path[700];
    struct stat st;
    struct dirent *e;
    pthread_t t;
    store_dir("scenery", dir, sizeof(dir));
    snprintf(path, sizeof(path), "%s", dir);
    *strrchr(path, '/') = 0;
    mkdir(path, 0755);                        /* /opt có thể chưa có */
    if (mkdir(dir, 0700) && errno != EEXIST) log_line("ảnh phong cảnh: không tạo được %s: %s", dir, strerror(errno));
    pthread_mutex_lock(&lock);
    DIR *d = opendir(dir);
    while (d && (e = readdir(d))) {
        int n = 0, used = 0;
        if (e->d_name[0] == '.') continue;
        snprintf(path, sizeof(path), "%s/%s", dir, e->d_name);
        bool whole = sscanf(e->d_name, "%d.bgr%n", &n, &used) == 1 && used && !e->d_name[used] && n > 0 && !stat(path, &st) && st.st_size == ALBUM_BYTES;
        if (!whole) { unlink(path); continue; }              /* tệp dở của lần tải bị ngắt */
        insert(n);
        if (count > SCENERY_KEEP) drop_oldest();
    }
    if (d) closedir(d);
    last = count ? have[count - 1] : (int)(time(NULL) % COUNT);          /* mỗi panel bắt đầu ở một chỗ */
    pthread_mutex_unlock(&lock);
    if (!pthread_create(&t, NULL, keeper, NULL)) pthread_detach(t);
}
