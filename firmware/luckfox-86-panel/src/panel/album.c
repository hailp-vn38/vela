#include "album.h"
#include "log.h"
#include "scenery.h"
#include "storage.h"
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/statvfs.h>
#include <time.h>
#include <unistd.h>

#define KEEP_FREE_MB 500                      /* chừa chỗ cho bản cập nhật firmware */

static const char *const EXT[] = { "bgr", "jpg", "sel" };
enum { PIXELS, THUMB, CHOSEN };
static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t asked = PTHREAD_COND_INITIALIZER;
static char dir[400];
static struct { int id; bool chosen; } photo[ALBUM_MAX];                   /* số tăng dần */
static int count, last_id;
static int uploading;                         /* đã nhận chỗ nhưng chưa xong */
static uint32_t version;
static int wanted[ALBUM_WANTED];
static struct { int id; uint32_t *px; } slot[ALBUM_WANTED];                /* px NULL mà id khác 0: đọc hỏng */

static void name(char out[512], int id, int part, const char *tail) { snprintf(out, 512, "%s/%d.%s%s", dir, id, EXT[part], tail); }

static void sync_dir(void)
{
    int fd = open(dir, O_RDONLY | O_CLOEXEC);
    if (fd >= 0) { fsync(fd); close(fd); }
}

static int by_number(const void *a, const void *b) { return *(const int *)a - *(const int *)b; }

static int index_of(int id)                   /* gọi khi đang giữ lock */
{
    for (int i = 0; i < count; i++) if (photo[i].id == id) return i;
    return -1;
}

/* ---- thêm, xóa ---- */

static bool full(void)
{
    struct statvfs v;
    return count + uploading >= ALBUM_MAX || statvfs(dir, &v) || ((uint64_t)v.f_bavail * v.f_frsize >> 20) < KEEP_FREE_MB;
}

bool album_full(void)
{
    pthread_mutex_lock(&lock);
    bool f = full();
    pthread_mutex_unlock(&lock);
    return f;
}

bool album_begin(album_upload_t *u)
{
    char path[512];
    memset(u, 0, sizeof(*u));
    pthread_mutex_lock(&lock);
    bool ok = !full();
    if (ok) { u->id = ++last_id; uploading++; }
    pthread_mutex_unlock(&lock);
    for (int i = 0; ok && i < 2; i++) {
        name(path, u->id, i, ".tmp");
        u->file[i] = fopen(path, "wbe");
        if (!u->file[i]) u->bad = true;
    }
    return ok;
}

void album_write(album_upload_t *u, const void *data, size_t n)
{
    const uint8_t *p = data;
    while (n && !u->bad) {
        bool pixels = u->got < ALBUM_BYTES;
        size_t part = pixels && n > ALBUM_BYTES - u->got ? ALBUM_BYTES - u->got : n;
        for (size_t i = 0; !pixels && i < part && u->got - ALBUM_BYTES + i < sizeof(u->head); i++) u->head[u->got - ALBUM_BYTES + i] = p[i];
        u->got += part;
        if (u->got > ALBUM_BYTES + ALBUM_THUMB_MAX || fwrite(p, 1, part, u->file[!pixels]) != part) u->bad = true;
        p += part;
        n -= part;
    }
}

int album_end(album_upload_t *u)
{
    char from[512], to[512];
    bool ok = !u->bad && u->got > ALBUM_BYTES + sizeof(u->head) && !memcmp(u->head, "\xff\xd8\xff", 3);
    for (int i = 0; i < 2; i++) {
        if (!u->file[i]) continue;
        if (ok && (fflush(u->file[i]) || fsync(fileno(u->file[i])))) ok = false;
        if (fclose(u->file[i])) ok = false;
    }
    for (int i = 1; ok && i >= 0; i--) {      /* điểm ảnh đổi tên sau cùng: có nó là ảnh đã trọn vẹn */
        name(from, u->id, i, ".tmp");
        name(to, u->id, i, "");
        ok = !rename(from, to);
    }
    if (ok) sync_dir();
    else for (int i = 0; i < 2; i++) {
        name(from, u->id, i, ".tmp");
        name(to, u->id, i, "");
        unlink(from);
        unlink(to);
    }
    pthread_mutex_lock(&lock);
    uploading--;
    if (ok) {
        photo[count].id = u->id;
        photo[count++].chosen = false;
        qsort(photo, (size_t)count, sizeof(*photo), by_number);       /* hai ảnh tải cùng lúc có thể xong ngược thứ tự */
        version++;
    }
    pthread_mutex_unlock(&lock);
    if (!ok) log_line("album: không lưu được ảnh");
    return ok ? u->id : 0;
}

bool album_remove(int id)
{
    char path[512];
    pthread_mutex_lock(&lock);
    int i = index_of(id);
    name(path, id, 0, "");
    bool ok = i >= 0 && (!unlink(path) || errno == ENOENT);
    if (ok) {
        memmove(photo + i, photo + i + 1, (size_t)(--count - i) * sizeof(*photo));
        version++;
        for (int k = THUMB; k <= CHOSEN; k++) { name(path, id, k, ""); unlink(path); }
    }
    pthread_mutex_unlock(&lock);
    if (ok) sync_dir();
    return ok;
}

/* ---- hỏi ---- */

int album_count(void)
{
    pthread_mutex_lock(&lock);
    int n = count;
    pthread_mutex_unlock(&lock);
    return n;
}

uint32_t album_version(void)
{
    pthread_mutex_lock(&lock);
    uint32_t v = version;
    pthread_mutex_unlock(&lock);
    return v;
}

int album_list(int *ids, int max)
{
    pthread_mutex_lock(&lock);
    int n = count < max ? count : max;
    for (int i = 0; i < n; i++) ids[i] = photo[count - 1 - i].id;
    pthread_mutex_unlock(&lock);
    return n;
}

bool album_choose(int id, bool on)
{
    char path[512];
    pthread_mutex_lock(&lock);
    int i = index_of(id);
    bool ok = i >= 0;
    name(path, id, CHOSEN, "");
    if (ok && on) {
        int fd = open(path, O_WRONLY | O_CREAT | O_CLOEXEC, 0600);
        ok = fd >= 0;
        if (ok) close(fd);
    } else if (ok) ok = !unlink(path) || errno == ENOENT;
    if (ok && photo[i].chosen != on) { photo[i].chosen = on; version++; }
    pthread_mutex_unlock(&lock);
    if (ok) sync_dir();
    return ok;
}

bool album_chosen(int id)
{
    pthread_mutex_lock(&lock);
    int i = index_of(id);
    bool c = i >= 0 && photo[i].chosen;
    pthread_mutex_unlock(&lock);
    return c;
}

static bool any_chosen(void)
{
    for (int i = 0; i < count; i++) if (photo[i].chosen) return true;
    return false;
}

bool album_shown(int id)
{
    pthread_mutex_lock(&lock);
    int i = index_of(id);
    bool s = i >= 0 && (photo[i].chosen || !any_chosen());
    pthread_mutex_unlock(&lock);
    return s;
}

int album_next(int id)
{
    int next = 0, newest = 0;
    pthread_mutex_lock(&lock);
    bool all = !any_chosen();
    for (int i = 0; i < count; i++) {
        if (!all && !photo[i].chosen) continue;
        newest = photo[i].id;
        if (newest < id) next = newest;
    }
    pthread_mutex_unlock(&lock);
    return next ? next : newest;
}

size_t album_thumb(int id, uint8_t *out, size_t cap)
{
    char path[512];
    pthread_mutex_lock(&lock);
    bool has = index_of(id) >= 0;
    pthread_mutex_unlock(&lock);
    name(path, id, 1, "");
    FILE *f = has ? fopen(path, "rbe") : NULL;
    if (!f) return 0;
    size_t n = fread(out, 1, cap, f);
    fclose(f);
    return n;
}

/* ---- đọc ảnh cho giao diện ---- */

static bool is_wanted(int id)
{
    for (int i = 0; i < ALBUM_WANTED; i++) if (wanted[i] == id) return true;
    return false;
}

static int find_slot(int id)
{
    for (int i = 0; i < ALBUM_WANTED; i++) if (slot[i].id == id) return i;
    return -1;
}

bool album_read(int id, uint32_t *out)
{
    char path[512];
    uint8_t row[ALBUM_SIDE * 3];
    if (id < 0) scenery_path(id, path, sizeof(path));
    else name(path, id, 0, "");
    FILE *f = fopen(path, "rbe");
    bool ok = f != NULL;
    for (int y = 0; ok && y < ALBUM_SIDE; y++) {
        ok = fread(row, sizeof(row), 1, f) == 1;
        for (int x = 0; ok && x < ALBUM_SIDE; x++) out[y * ALBUM_SIDE + x] = 0xff000000u | (uint32_t)row[3 * x + 2] << 16 | (uint32_t)row[3 * x + 1] << 8 | row[3 * x];
    }
    if (f) fclose(f);
    return ok;
}

static void *reader(void *unused)
{
    (void)unused;
    pthread_mutex_lock(&lock);
    for (;;) {
        int id = 0;
        for (int i = 0; i < ALBUM_WANTED && !id; i++) if (wanted[i] && find_slot(wanted[i]) < 0) id = wanted[i];
        if (!id) { pthread_cond_wait(&asked, &lock); continue; }
        pthread_mutex_unlock(&lock);
        uint32_t *px = malloc(ALBUM_SIDE * ALBUM_SIDE * sizeof(*px));
        if (px && !album_read(id, px)) { free(px); px = NULL; }
        pthread_mutex_lock(&lock);
        int i = find_slot(0);                 /* album_want() đã bỏ mọi ảnh không còn cần, nên ảnh còn cần thì luôn có chỗ */
        if (is_wanted(id) && i >= 0) { slot[i].id = id; slot[i].px = px; }
        else free(px);
    }
    return NULL;
}

void album_want(const int *ids, int n)
{
    pthread_mutex_lock(&lock);
    for (int i = 0; i < ALBUM_WANTED; i++) wanted[i] = i < n ? ids[i] : 0;
    for (int i = 0; i < ALBUM_WANTED; i++) {
        if (!slot[i].id || is_wanted(slot[i].id)) continue;
        free(slot[i].px);
        slot[i].px = NULL;
        slot[i].id = 0;
    }
    pthread_cond_signal(&asked);
    pthread_mutex_unlock(&lock);
}

album_state_t album_photo(int id, uint32_t *out)
{
    pthread_mutex_lock(&lock);
    int i = find_slot(id);
    album_state_t s = i < 0 ? ALBUM_WAIT : slot[i].px ? ALBUM_READY : ALBUM_GONE;
    if (s == ALBUM_READY) memcpy(out, slot[i].px, ALBUM_SIDE * ALBUM_SIDE * sizeof(*out));
    pthread_mutex_unlock(&lock);
    return s;
}

void album_init(void)
{
    char path[512], tail[8];
    struct stat st;
    struct dirent *e;
    pthread_t t;
    store_dir("album", dir, sizeof(dir));
    snprintf(path, sizeof(path), "%s", dir);
    *strrchr(path, '/') = 0;
    mkdir(path, 0755);                        /* /opt có thể chưa có */
    if (mkdir(dir, 0700) && errno != EEXIST) log_line("album: không tạo được %s: %s", dir, strerror(errno));
    pthread_mutex_lock(&lock);
    version = (uint32_t)time(NULL);           /* khác lần chạy trước, để trang web đang mở biết mà hỏi lại */
    DIR *d = opendir(dir);
    while (d && (e = readdir(d))) {
        int id = 0, used = 0;
        if (sscanf(e->d_name, "%d.%3[a-z]%n", &id, tail, &used) < 2 || id <= 0) continue;
        if (id > last_id) last_id = id;
        snprintf(path, sizeof(path), "%s/%s", dir, e->d_name);
        bool pixels = !strcmp(tail, EXT[PIXELS]);
        if (!pixels && strcmp(tail, EXT[THUMB]) && strcmp(tail, EXT[CHOSEN])) continue;
        if (!strcmp(e->d_name + used, ".tmp")) { unlink(path); continue; }
        if (e->d_name[used]) continue;
        if (pixels) {
            if (!stat(path, &st) && st.st_size == ALBUM_BYTES && count < ALBUM_MAX) photo[count++].id = id;
        } else {
            char whole[512];
            name(whole, id, 0, "");
            if (access(whole, F_OK)) unlink(path);
        }
    }
    if (d) closedir(d);
    qsort(photo, (size_t)count, sizeof(*photo), by_number);
    for (int i = 0; i < count; i++) { name(path, photo[i].id, CHOSEN, ""); photo[i].chosen = !access(path, F_OK); }
    pthread_mutex_unlock(&lock);
    if (!pthread_create(&t, NULL, reader, NULL)) pthread_detach(t);
}
