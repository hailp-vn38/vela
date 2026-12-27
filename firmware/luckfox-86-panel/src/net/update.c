#include "update.h"
#include "cJSON.h"
#include "device.h"
#include "http.h"
#include "log.h"
#include "sha256.h"
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>

#ifndef UPDATE_POLL_S
#define UPDATE_POLL_S 900
#endif
#ifndef TRIAL_ALIVE_S
#define TRIAL_ALIVE_S 60                      /* bản mới phải sống được từng này rồi mới hỏi server để xác nhận */
#endif
#ifndef TRIAL_LIMIT_S
#define TRIAL_LIMIT_S 600                     /* quá lâu chưa xác nhận được: trả về bản cũ */
#endif
#ifndef TRIAL_RETRY_S
#define TRIAL_RETRY_S 15
#endif
#define EXIT_ROLLBACK 75                      /* S99lvgl hiểu mã này là bỏ bản đang chạy thử */
#define TIMEOUT_MS 10000
#define SIZE_MAX_BYTES (32 << 20)
#define PATH 512

static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
static pthread_mutex_t disk = PTHREAD_MUTEX_INITIALIZER;     /* giữ khi hỏi, tải hay đổi bản: không cài bản đang bị xóa */
static update_state_t state;
static int percent;
static bool asked;
static char running[UPDATE_BUILD], next[UPDATE_BUILD];       /* next: bản đang tải hoặc chờ cài */

static const char *root(void) { const char *e = getenv("VELA_UPDATE_DIR"); return e ? e : "/usr/lib/vela"; }

static bool is_hash(const char *s) { return strlen(s) == 64 && strspn(s, "0123456789abcdef") == 64; }

static void in_root(char *out, const char *name) { snprintf(out, PATH, "%s/%s", root(), name); }

static bool on_trial(void)
{
    char p[PATH];
    in_root(p, "trial");
    return !access(p, F_OK);
}

static bool usable(const char *build)         /* bản bị trả về thì S99lvgl đã xóa */
{
    char p[PATH + 16];
    snprintf(p, sizeof(p), "%s/%s/vela-panel", root(), build);
    return !access(p, X_OK);
}

/* ---- lời mời của server ---- */

static void identity(char *out, size_t cap) { snprintf(out, cap, "Device-Id: %s\r\nClient-Id: %s\r\n", device_id(), device_client_id()); }

static const char *text(const cJSON *o, const char *k)
{
    const cJSON *v = cJSON_GetObjectItemCaseSensitive(o, k);
    return cJSON_IsString(v) ? v->valuestring : "";
}

static bool read_file(const cJSON *f, update_file_t *out)
{
    const char *kind = text(f, "kind"), *url = text(f, "url"), *sha = text(f, "sha256");
    const cJSON *size = cJSON_GetObjectItemCaseSensitive(f, "size");
    const char *name = !strcmp(kind, "app") ? "vela-panel" : !strcmp(kind, "music") ? "music-player" : NULL;
    if (!name || !is_hash(sha) || strlen(url) >= sizeof(out->url)) return false;
    if (!cJSON_IsNumber(size) || size->valuedouble < 1 || size->valuedouble > SIZE_MAX_BYTES) return false;
    strcpy(out->name, name);
    strcpy(out->url, url);
    strcpy(out->sha256, sha);
    out->size = (int64_t)size->valuedouble;
    return true;
}

bool update_parse(const char *json, update_offer_t *o)
{
    memset(o, 0, sizeof(*o));
    cJSON *top = cJSON_Parse(json);
    const cJSON *fw = cJSON_GetObjectItemCaseSensitive(top, "firmware"), *f;
    const char *build = text(fw, "build_id");
    bool ok = is_hash(build);
    if (ok) strcpy(o->build, build);
    cJSON_ArrayForEach(f, cJSON_GetObjectItemCaseSensitive(fw, "files")) {
        if (ok && o->count < 2 && read_file(f, &o->file[o->count])) o->count++;
        else ok = false;
    }
    cJSON_Delete(top);
    /* Phải có ứng dụng, đứng trước trình phát nhạc nếu có */
    return ok && o->count && !strcmp(o->file[0].name, "vela-panel") && (o->count == 1 || !strcmp(o->file[1].name, "music-player"));
}

void update_request(char *out, size_t cap)
{
    char build[96] = "", update[160] = "";
    bool trial = on_trial();
    pthread_mutex_lock(&lock);
    if (running[0]) {
        snprintf(build, sizeof(build), ",\"build_id\":\"%s\"", running);
        int n = snprintf(update, sizeof(update), ",\"update\":{\"poll_seconds\":%d%s", UPDATE_POLL_S, trial ? ",\"trial\":true" : "");
        snprintf(update + n, sizeof(update) - (size_t)n, next[0] ? ",\"build_id\":\"%s\"}" : "}", next);
    }
    pthread_mutex_unlock(&lock);
    snprintf(out, cap, "{\"application\":{\"version\":\"" FIRMWARE_VERSION "\"%s},"
             "\"board\":{\"type\":\"luckfox-86-panel\",\"name\":\"luckfox-86-panel-1408\"}%s}", build, update);
}

/* ---- file trong thư mục cập nhật ---- */

static void sync_dir(const char *dir)
{
    int fd = open(dir, O_RDONLY | O_CLOEXEC);
    if (fd >= 0) { fsync(fd); close(fd); }
}

/* Ghi ra file tạm rồi đổi tên: lúc nào cũng có trọn bản cũ hoặc trọn bản mới */
static bool put(const char *name, const char *val)
{
    char to[PATH], tmp[PATH + 8];
    in_root(to, name);
    snprintf(tmp, sizeof(tmp), "%s.tmp", to);
    FILE *f = fopen(tmp, "we");
    bool ok = f && fprintf(f, "%s\n", val) > 0 && !fflush(f) && !fsync(fileno(f));
    if (f && fclose(f)) ok = false;
    if (!ok || rename(tmp, to)) { log_line("cập nhật: ghi %s hỏng: %s", name, strerror(errno)); unlink(tmp); return false; }
    sync_dir(root());
    return true;
}

static void take(const char *name, char *out, size_t cap)
{
    char p[PATH];
    in_root(p, name);
    out[0] = 0;
    FILE *f = fopen(p, "re");
    if (!f) return;
    if (!fgets(out, (int)cap, f)) out[0] = 0;
    out[strcspn(out, "\r\n")] = 0;
    fclose(f);
}

static void drop(const char *name)
{
    char p[PATH];
    in_root(p, name);
    if (!unlink(p)) sync_dir(root());
}

static void remove_build(const char *build)
{
    static const char *const FILES[] = { "vela-panel", "music-player" };
    char p[PATH + 32], dir[PATH];
    in_root(dir, build);
    for (int i = 0; i < 2; i++) { snprintf(p, sizeof(p), "%s/%s", dir, FILES[i]); unlink(p); }
    rmdir(dir);
}

/* Chỉ gọi khi bản đang chạy đã được xác nhận: chừa đúng bản đó */
static void remove_others(void)
{
    DIR *d = opendir(root());
    struct dirent *e;
    while (d && (e = readdir(d))) if (is_hash(e->d_name) && strcmp(e->d_name, running)) remove_build(e->d_name);
    if (d) closedir(d);
}

/* ---- tải ---- */

typedef struct { FILE *f; sha256_t sha; int64_t got, limit, before, total; } sink_t;

static bool save(void *arg, const void *data, size_t n)
{
    sink_t *s = arg;
    s->got += (int64_t)n;
    if (s->got > s->limit || fwrite(data, 1, n, s->f) != n) return false;
    sha256_add(&s->sha, data, n);
    pthread_mutex_lock(&lock);
    percent = (int)((s->before + s->got) * 100 / s->total);
    pthread_mutex_unlock(&lock);
    return true;
}

static bool fetch(const char *dir, const update_file_t *file, int64_t before, int64_t total)
{
    char path[PATH + 32], hash[65], headers[300];
    url_t u;
    if (url_parse(file->url, &u)) return false;
    snprintf(path, sizeof(path), "%s/%s", dir, file->name);
    sink_t s = { .f = fopen(path, "we"), .limit = file->size, .before = before, .total = total };
    if (!s.f) return false;
    sha256_init(&s.sha);
    identity(headers, sizeof(headers));
    int st = http_get_stream(&u, headers, save, &s, TIMEOUT_MS);
    bool ok = st == 200 && s.got == file->size && !fflush(s.f) && !fchmod(fileno(s.f), 0755) && !fsync(fileno(s.f));
    if (fclose(s.f)) ok = false;
    sha256_hex(&s.sha, hash);
    if (ok && !strcmp(hash, file->sha256)) return true;
    log_line("cập nhật: tải %s hỏng, mã %d, được %lld/%lld byte", file->name, st, (long long)s.got, (long long)file->size);
    return false;
}

static bool download(const update_offer_t *o)
{
    char dir[PATH];
    int64_t total = 0, before = 0;
    bool ok;
    in_root(dir, o->build);
    remove_others();
    for (int i = 0; i < o->count; i++) total += o->file[i].size;
    ok = !mkdir(dir, 0755);
    for (int i = 0; ok && i < o->count; before += o->file[i++].size) ok = fetch(dir, &o->file[i], before, total);
    if (ok) { sync_dir(dir); ok = put("staged", o->build); }
    if (!ok) remove_build(o->build);
    return ok;
}

/* ---- luồng nền ---- */

static void set_state(update_state_t s, const char *build)
{
    pthread_mutex_lock(&lock);
    state = s;
    percent = 0;
    if (build != next) snprintf(next, sizeof(next), "%s", build);
    pthread_mutex_unlock(&lock);
}

static void unstage(void)
{
    char staged[UPDATE_BUILD];
    take("staged", staged, sizeof(staged));
    drop("staged");
    if (is_hash(staged) && strcmp(staged, running)) remove_build(staged);
}

/* false: không hỏi được server */
static bool ask(char *reply, size_t cap)
{
    char addr[SERVER_MAX], url[SERVER_MAX + 40], headers[300], body[512];
    url_t u;
    server_address(addr, sizeof(addr));
    if (!addr[0] || server_ota_url(addr, url, sizeof(url)) || url_parse(url, &u)) return false;
    identity(headers, sizeof(headers));
    update_request(body, sizeof(body));
    return http_post_json(&u, headers, body, reply, cap, TIMEOUT_MS) == 200;
}

static bool check(void)
{
    static char reply[8192];
    static update_offer_t offer;
    char staged[UPDATE_BUILD];
    take("staged", staged, sizeof(staged));
    if (!staged[0]) set_state(UPDATE_CHECKING, "");
    if (!ask(reply, sizeof(reply))) {
        if (!staged[0]) set_state(UPDATE_UNREACHABLE, "");
        return false;
    }
    if (on_trial()) {
        drop("trial");
        log_line("cập nhật: bản %.12s chạy tốt", running);
        if (!ask(reply, sizeof(reply))) return true;       /* báo lại ngay là đã giữ bản này; hỏng thì lần hỏi sau báo */
    }
    bool wanted = update_parse(reply, &offer) && strcmp(offer.build, running);
    if (wanted && !strcmp(offer.build, staged)) return true;               /* đã tải rồi, vẫn đang chờ rảnh */
    set_state(UPDATE_NONE, "");
    if (staged[0]) unstage();                 /* người quản trị đã hủy hoặc chọn bản khác */
    if (!wanted) return true;
    set_state(UPDATE_DOWNLOADING, offer.build);
    bool ok = download(&offer);
    log_line("cập nhật: tải bản %.12s %s", offer.build, ok ? "xong, chờ panel rảnh" : "hỏng");
    set_state(ok ? UPDATE_READY : UPDATE_FAILED, ok ? offer.build : "");
    return true;
}

static int64_t now_s(void)
{
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec;
}

/* Chờ tới lượt sau, hoặc tới khi có người bấm kiểm tra. Đo bằng đồng hồ chạy đều: NTP chỉnh giờ không làm ngắn hay dài ra */
static void rest(int seconds)
{
    for (int64_t end = now_s() + seconds; now_s() < end; usleep(500000)) {
        pthread_mutex_lock(&lock);
        bool now = asked;
        asked = false;
        pthread_mutex_unlock(&lock);
        if (now) return;
    }
}

static void *work(void *arg)
{
    (void)arg;
    int64_t started = now_s();
    while (on_trial() && now_s() - started < TRIAL_ALIVE_S) sleep(1);
    for (;;) {
        pthread_mutex_lock(&disk);
        bool ok = check();
        pthread_mutex_unlock(&disk);
        if (!on_trial()) { rest(UPDATE_POLL_S); continue; }
        if (!ok && now_s() - started > TRIAL_LIMIT_S) {
            log_line("cập nhật: bản %.12s không nối được server, quay về bản cũ", running);
            _exit(EXIT_ROLLBACK);
        }
        rest(TRIAL_RETRY_S);
    }
    return NULL;
}

void update_start(void)
{
    char staged[UPDATE_BUILD];
    const char *build = getenv("VELA_BUILD"); /* S99lvgl đặt, chỉ khi chạy từ thư mục cập nhật */
    pthread_t t;
    if (!build || !is_hash(build)) return;
    strcpy(running, build);
    take("staged", staged, sizeof(staged));
    if (is_hash(staged) && strcmp(staged, running) && usable(staged)) set_state(UPDATE_READY, staged);
    else { drop("staged"); set_state(UPDATE_NONE, ""); }
    if (pthread_create(&t, NULL, work, NULL)) log_line("cập nhật: không tạo được luồng");
    else pthread_detach(t);
}

void update_check(void)
{
    pthread_mutex_lock(&lock);
    asked = true;
    pthread_mutex_unlock(&lock);
}

update_state_t update_state(int *pct)
{
    pthread_mutex_lock(&lock);
    update_state_t s = state;
    if (pct) *pct = percent;
    pthread_mutex_unlock(&lock);
    return s;
}

bool update_install(void)
{
    char build[UPDATE_BUILD];
    if (pthread_mutex_trylock(&disk)) return false;       /* đang hỏi server: lần gọi sau */
    pthread_mutex_lock(&lock);
    strcpy(build, state == UPDATE_READY ? next : "");
    pthread_mutex_unlock(&lock);
    if (!build[0] || !usable(build) || on_trial()) { pthread_mutex_unlock(&disk); return false; }
    /* Mất điện ở bất kỳ bước nào vẫn còn một bản chạy được: "current" đổi sau cùng */
    if (put("previous", running) && put("trial", "0") && put("current", build)) {
        drop("staged");
        log_line("cập nhật: chuyển sang bản %.12s", build);
        return true;                          /* vẫn giữ disk: luồng nền không được đụng vào nữa */
    }
    drop("trial");
    set_state(UPDATE_FAILED, "");
    unstage();
    pthread_mutex_unlock(&disk);
    return false;
}
