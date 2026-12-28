/* SHA-256, đọc lời mời; rồi tải, cài và xác nhận bản mới với server giả (VELA_SERVER, mock_server.py) */
#include "sha256.h"
#include "update.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <unistd.h>

static int fails;
#define CHECK(c) do { if (!(c)) { printf("FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); fails++; } } while (0)

#define OLD "1111111111111111111111111111111111111111111111111111111111111111"
static char dir[256];

static void hash(void)
{
    char out[65];
    sha256_t s;
    sha256_init(&s);
    sha256_hex(&s, out);
    CHECK(!strcmp(out, "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"));
    sha256_init(&s);
    sha256_add(&s, "abcdbcdecdefdefgefghfghighijhijk", 32);
    sha256_add(&s, "ijkljklmklmnlmnomnopnopq", 24);
    sha256_hex(&s, out);
    CHECK(!strcmp(out, "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"));
    sha256_init(&s);
    for (int i = 0; i < 1000000; i += 1000) { char a[1000]; memset(a, 'a', sizeof(a)); sha256_add(&s, a, sizeof(a)); }
    sha256_hex(&s, out);
    CHECK(!strcmp(out, "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"));
}

#define FILE_JSON(kind, size) "{\"kind\":\"" kind "\",\"url\":\"http://a/b\",\"size\":" size ",\"sha256\":\"" OLD "\"}"
#define OFFER(build, files) "{\"firmware\":{\"version\":\"1\",\"build_id\":\"" build "\",\"files\":[" files "]}}"

static void parse(void)
{
    update_offer_t o;
    CHECK(update_parse(OFFER(OLD, FILE_JSON("app", "5")), &o) && o.count == 1 && o.file[0].size == 5);
    CHECK(update_parse(OFFER(OLD, FILE_JSON("app", "5") "," FILE_JSON("music", "7")), &o) && !strcmp(o.file[1].name, "music-player"));
    static const char *const BAD[] = {
        "", "{}", "{\"firmware\":{\"version\":\"\",\"url\":\"\"}}", OFFER(OLD, ""),
        OFFER("../../../etc", FILE_JSON("app", "5")),                /* mã bản build thành tên thư mục */
        OFFER(OLD, FILE_JSON("music", "5")), OFFER(OLD, FILE_JSON("app", "0")), OFFER(OLD, FILE_JSON("app", "99999999")),
        OFFER(OLD, FILE_JSON("app", "5") "," FILE_JSON("app", "5")), OFFER(OLD, FILE_JSON("app", "5") "," FILE_JSON("boot", "5")),
    };
    for (unsigned i = 0; i < sizeof(BAD) / sizeof(*BAD); i++) CHECK(!update_parse(BAD[i], &o));
}

static char *slurp(const char *name)
{
    static char s[4][80];
    static int k;
    char p[400], *out = s[k = (k + 1) % 4];
    snprintf(p, sizeof(p), "%s/%s", dir, name);
    FILE *f = fopen(p, "r");
    out[0] = 0;
    if (!f) return out;
    if (!fgets(out, 80, f)) out[0] = 0;
    out[strcspn(out, "\n")] = 0;
    fclose(f);
    return out;
}

static void put(const char *name, const char *val)
{
    char p[400];
    snprintf(p, sizeof(p), "%s/%s", dir, name);
    FILE *f = fopen(p, "w");
    if (f) { fprintf(f, "%s\n", val); fclose(f); }
}

static bool exists(const char *name)
{
    char p[400];
    snprintf(p, sizeof(p), "%s/%s", dir, name);
    return !access(p, F_OK);
}

static update_state_t settle(update_state_t want)
{
    for (int i = 0; i < 80 && update_state(NULL) != want; i++) usleep(50000);
    return update_state(NULL);
}

/* Mỗi lần chạy một tiến trình riêng, như trên bo. Trả về mã thoát */
static int run(const char *device, const char *build, void (*body)(void))
{
    fflush(stdout);
    pid_t pid = fork();
    if (!pid) {
        fails = 0;
        setenv("VELA_DEVICE_ID", device, 1);
        setenv("VELA_BUILD", build, 1);
        update_start();
        body();
        fflush(stdout);
        _exit(fails ? 1 : 0);
    }
    int st = 0;
    waitpid(pid, &st, 0);
    return WIFEXITED(st) ? WEXITSTATUS(st) : -1;
}

static void body_ready(void)
{
    char want[80], body[512];
    CHECK(settle(UPDATE_READY) == UPDATE_READY);
    snprintf(want, sizeof(want), "%s", slurp("staged"));
    CHECK(strlen(want) == 64);
    update_request(body, sizeof(body));
    CHECK(strstr(body, OLD) && strstr(body, want));
    char file[200];
    struct stat st;
    snprintf(file, sizeof(file), "%s/%s/music-player", dir, want);
    CHECK(!stat(file, &st) && (st.st_mode & 0111) && st.st_size == 300000);
    CHECK(!strcmp(slurp("current"), OLD));
}

static void body_install(void)
{
    char want[80];
    CHECK(update_state(NULL) == UPDATE_READY);        /* bản tải từ lần chạy trước */
    snprintf(want, sizeof(want), "%s", slurp("staged"));
    bool done = false;
    for (int i = 0; i < 80 && !(done = update_install()); i++) usleep(50000);
    CHECK(done && !strcmp(slurp("current"), want) && !strcmp(slurp("previous"), OLD) && exists("trial") && !exists("staged"));
}

static void body_confirm(void)
{
    CHECK(exists("trial"));
    for (int i = 0; i < 80 && exists("trial"); i++) usleep(50000);
    CHECK(!exists("trial") && settle(UPDATE_NONE) == UPDATE_NONE);
}

static void body_trial(void)
{
    char body[512];
    update_check();                                   /* bấm kiểm tra không rút ngắn thời gian chạy thử */
    usleep(200000);
    update_request(body, sizeof(body));
    CHECK(exists("trial") && strstr(body, "\"trial\":true"));
}

static void body_gone(void) { CHECK(update_state(NULL) != UPDATE_READY && !update_install() && !exists("staged")); }
static void body_wait(void) { sleep(10); }
static void body_bad(void) { CHECK(settle(UPDATE_FAILED) == UPDATE_FAILED && !exists("staged")); }
static void body_cancel(void) { CHECK(settle(UPDATE_NONE) == UPDATE_NONE && !exists("staged")); }
static void body_off(void)
{
    char body[512];
    update_request(body, sizeof(body));
    CHECK(update_state(NULL) == UPDATE_OFF && !update_install() && !strstr(body, "build_id") && strstr(body, "\"version\""));
}

int main(void)
{
    const char *home = getenv("HOME");
    snprintf(dir, sizeof(dir), "%s/slots", home ? home : ".");
    mkdir(dir, 0755);
    setenv("VELA_UPDATE_DIR", dir, 1);
    hash();
    parse();
    put("current", OLD);
    CHECK(!run("update", "", body_off));
    CHECK(!run("badsum", OLD, body_bad));
    CHECK(!run("update", OLD, body_ready));
    CHECK(!run("plain", OLD, body_cancel));           /* server thôi mời: bỏ bản đã tải */
    CHECK(!run("update", OLD, body_ready));
    CHECK(!run("update", OLD, body_install));
    char now[80];
    snprintf(now, sizeof(now), "%s", slurp("current"));
    CHECK(!run("update", now, body_trial));
    CHECK(!run("update", now, body_confirm));
    put("staged", OLD);                               /* bản đã bị S99lvgl xóa sau khi quay về */
    CHECK(!run("plain", now, body_gone));
    put("trial", "1");
    setenv("VELA_SERVER", "127.0.0.1:1", 1);
    CHECK(run("update", now, body_wait) == 75);       /* không nối được server: xin quay về bản cũ */
    printf(fails ? "update: %d lỗi\n" : "update: ok\n", fails);
    return fails != 0;
}
