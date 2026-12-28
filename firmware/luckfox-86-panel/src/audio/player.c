#include "player.h"
#include "cJSON.h"
#include "lang.h"
#include "log.h"
#include "song_lyrics.h"
#include "music_catalog.h"
#include "pcm.h"
#include "speaker.h"
#include "storage.h"
#include "utf8.h"
#include <fcntl.h>
#include <poll.h>
#include <pthread.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

#ifndef MUSIC_PLAYER_BIN
#define MUSIC_PLAYER_BIN "/usr/bin/music-player"
#endif
#define QUEUE 64
#define PLAYED 8                              /* số bài đã nghe giữ lại để bấm lùi */
#define FAILS 3                               /* hỏng liền bấy nhiêu bài thì thôi, không nhảy bài mãi */
#define TICK_MS 1600                          /* music-player báo vị trí mỗi giây, có khi cách nhau 1,4 giây; quá lâu không báo là đang chờ mạng */
#define PIPE_BYTES 4096                       /* ~40 ms: tua hoặc đổi bài thì tiếng cũ còn sót không đáng kể */

static pthread_mutex_t mu = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t cv = PTHREAD_COND_INITIALIZER;
static void (*changed)(void);

static player_t st;
static bool dead;                             /* bài hiện tại không còn trong music-player: phát tiếp là phải mở lại */
static bool starving;                         /* hết hàng đợi, có bài mới là phát luôn */
static track_t queue[QUEUE];
static struct { char query[128]; track_t found[PLAYER_FOUND]; int n; } finder[FINDERS];      /* n: như player_found() */
static int queued, now, fails;
static char again_id[32];                     /* bài vừa mở lại sau khi đứt mạng, và chỗ đứt */
static int again_at;
static char wanted[128];      /* wanted: tìm xong thì phát */

static uint32_t cover[PLAYER_COVER * PLAYER_COVER];
static char cover_id[32];                     /* bìa đang giữ là của bài này */
static unsigned covers;                       /* tăng mỗi lần có bìa mới */

static int holds;
static bool sounding, asked;
static int place;                             /* vị trí trong bài, mili giây, đúng vào lúc place_at */
static int64_t place_at;
static int to_child = -1, pcm[2] = { -1, -1 };          /* pcm: [0] ta đọc, [1] là stdout của tiến trình con */

/* Các hàm tên có đuôi _l: gọi khi đang giữ mu */
static bool playing_l(void) { return st.on && !st.paused && !dead; }

static int64_t now_ms(void)
{
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (int64_t)t.tv_sec * 1000 + t.tv_nsec / 1000000;
}

static int ms_l(void)
{
    int64_t gone = sounding && playing_l() ? now_ms() - place_at : 0;
    return place + (int)(gone < TICK_MS ? gone : TICK_MS);
}

/* Gọi khi vị trí nhảy, và ngay trước khi tiếng bật hoặc tắt */
static void place_l(int ms) { place = ms; place_at = now_ms(); }

static void notify(void)
{
    pthread_cond_broadcast(&cv);
    if (changed) changed();
}

/* ---- tiến trình con ---- */

static void *events_thread(void *arg);
typedef struct { pid_t pid; int fd; } child_t;

static bool spawn_l(void)
{
    int in[2], err[2];
    const char *bin = getenv("VELA_MUSIC_PLAYER");
    char cache[512];
    store_dir("music", cache, sizeof(cache));
    if (!bin) bin = MUSIC_PLAYER_BIN;
    if (pcm[0] < 0 || access(bin, X_OK) || pipe(in)) return false;
    if (pipe(err)) { close(in[0]); close(in[1]); return false; }
    for (int i = 0; i < 2; i++) { fcntl(in[i], F_SETFD, FD_CLOEXEC); fcntl(err[i], F_SETFD, FD_CLOEXEC); }
    pid_t pid = fork();
    if (pid == 0) {
        dup2(in[0], 0);
        dup2(pcm[1], 1);
        dup2(err[1], 2);
        execl(bin, bin, cache, (char *)NULL);
        _exit(127);
    }
    close(in[0]);
    close(err[1]);
    child_t *c = pid > 0 ? malloc(sizeof(*c)) : NULL;
    pthread_t t;
    if (c) *c = (child_t){ pid, err[0] };
    if (!c || pthread_create(&t, NULL, events_thread, c)) {
        close(in[1]);                         /* tiến trình con thấy hết stdin thì tự thoát */
        close(err[0]);
        free(c);
        return false;
    }
    pthread_detach(t);
    to_child = in[1];
    return true;
}

/* Gửi rồi xóa o */
static bool send_json_l(cJSON *o)
{
    if (to_child < 0 && !spawn_l()) {
        log_line("nhạc: không chạy được music-player");
        cJSON_Delete(o);
        return false;
    }
    char *s = cJSON_PrintUnformatted(o);
    size_t n = strlen(s);
    s[n] = '\n';                              /* thay ký tự kết thúc: không in như chuỗi nữa */
    bool ok = write(to_child, s, n + 1) == (ssize_t)n + 1;
    free(s);
    cJSON_Delete(o);
    return ok;
}

/* {"cmd": cmd, key: text} hoặc {"cmd": cmd, "at": at} khi at >= 0 */
static bool send_l(const char *cmd, const char *key, const char *text, int at)
{
    cJSON *o = cJSON_CreateObject();
    cJSON_AddStringToObject(o, "cmd", cmd);
    if (key) cJSON_AddStringToObject(o, key, text);
    if (at >= 0) cJSON_AddNumberToObject(o, "at", at);
    return send_json_l(o);
}

/* ---- hàng đợi ---- */

static void broken_l(const char *why)
{
    place_l(ms_l());
    song_lyrics_lost();
    dead = st.paused = true;
    starving = false;
    snprintf(st.error, sizeof(st.error), "%s", why);
}

static void open_l(int i, int at)
{
    now = i;
    st.on = true;
    st.paused = dead = starving = false;
    st.track = queue[i];
    song_lyrics_want(st.track.id);
    st.at = at;
    place_l(at * 1000);
    st.error[0] = 0;
    if (!send_l("play", "id", st.track.id, at)) { broken_l(tr("Không chạy được trình phát nhạc")); return; }
    if (i == queued - 1) send_l("radio", "id", st.track.id, -1);
}

/* Hết hàng đợi: hỏi thêm, on_radio_l() phát tiếp */
static void starve_l(void) { starving = true; send_l("radio", "id", queue[queued - 1].id, -1); }

/* false = chưa có bài nào sau bài này */
static bool advance_l(void)
{
    int left = queued - now - 1;
    if (left < 1) return false;
    if (st.shuffle) {
        int k = now + 1 + rand() % left;
        track_t t = queue[now + 1];
        queue[now + 1] = queue[k];
        queue[k] = t;
    }
    open_l(now + 1, 0);
    return true;
}

static void play_list_l(const track_t *t, int n, int at)
{
    memcpy(queue, t, sizeof(*t) * (size_t)n);
    if (st.shuffle) {                         /* để các bài đứng trước cũng tới lượt */
        queue[0] = t[at];
        queue[at] = t[0];
        at = 0;
    }
    queued = n;
    fails = 0;
    again_id[0] = 0;
    asked = true;
    wanted[0] = 0;
    open_l(at, 0);
}

static void play_l(const track_t *t) { play_list_l(t, 1, 0); }

static bool in_queue_l(const char *id)
{
    for (int i = 0; i < queued; i++) if (!strcmp(queue[i].id, id)) return true;
    return false;
}

/* ---- sự kiện từ music-player ---- */

static const char *str(const cJSON *o, const char *key)
{
    const char *s = cJSON_GetStringValue(cJSON_GetObjectItemCaseSensitive(o, key));
    return s ? s : "";
}

static int num(const cJSON *o, const char *key)
{
    const cJSON *v = cJSON_GetObjectItemCaseSensitive(o, key);
    return cJSON_IsNumber(v) ? v->valueint : 0;
}

track_t player_track(const cJSON *o)
{
    track_t t = { .seconds = num(o, "seconds") };
    utf8_append(t.id, sizeof(t.id), str(o, "id"));
    utf8_append(t.title, sizeof(t.title), str(o, "title"));
    utf8_append(t.artist, sizeof(t.artist), str(o, "artist"));
    return t;
}

static void search_failed_l(void) { for (int k = 0; k < FINDERS; k++) if (finder[k].n == -1) finder[k].n = -2; }

static void on_results_l(const cJSON *e)
{
    const cJSON *list = cJSON_GetObjectItemCaseSensitive(e, "tracks"), *t;
    const char *query = str(e, "query");
    for (int k = 0; k < FINDERS; k++) {
        if (strcmp(query, finder[k].query)) continue;
        finder[k].n = 0;
        cJSON_ArrayForEach(t, list) if (finder[k].n < PLAYER_FOUND) finder[k].found[finder[k].n++] = player_track(t);
    }
    if (!wanted[0] || strcmp(query, wanted)) return;
    wanted[0] = 0;
    if (!cJSON_GetArraySize(list)) { broken_l(tr("Không tìm thấy bài này")); return; }
    bool was = asked;                         /* phiên thoại đã xong từ lâu thì không tính là vừa yêu cầu */
    track_t first = player_track(cJSON_GetArrayItem(list, 0));
    play_l(&first);
    asked = was;
}

static void on_radio_l(const cJSON *e)
{
    const cJSON *t;
    if (!queued || strcmp(str(e, "id"), queue[queued - 1].id)) return;       /* đã sang hàng đợi khác */
    int drop = now > PLAYED ? now - PLAYED : 0;
    memmove(queue, queue + drop, sizeof(*queue) * (size_t)(queued - drop));
    queued -= drop;
    now -= drop;
    cJSON_ArrayForEach(t, cJSON_GetObjectItemCaseSensitive(e, "tracks")) {
        track_t n = player_track(t);
        if (queued < QUEUE && n.id[0] && !in_queue_l(n.id)) queue[queued++] = n;
    }
    if (starving && !advance_l()) st.on = starving = false;
}

static void on_error_l(const char *why)
{
    log_line("nhạc: %s", why);
    if (!strncmp(why, "search:", 7)) {
        search_failed_l();
        if (wanted[0]) { wanted[0] = 0; broken_l(tr("Chưa tìm được, kiểm tra Wi-Fi")); }
    }
    if (!strncmp(why, "radio:", 6) && starving) st.on = starving = false;
}

static void on_failed_l(const char *reason)
{
    log_line("nhạc: không phát được %s: %s", st.track.id, reason);
    bool again = strcmp(again_id, st.track.id) || st.at >= again_at + 10;
    if (!strcmp(reason, "network") && again) {        /* đứt giữa chừng: mở lại một lần ngay chỗ đang nghe */
        bool paused = st.paused;
        strcpy(again_id, st.track.id);
        again_at = st.at;
        open_l(now, st.at);
        if (paused) { st.paused = true; send_l("pause", NULL, NULL, -1); }
    } else if (!strcmp(reason, "network")) broken_l(tr("Mất mạng, chưa phát được"));
    else if (!strcmp(reason, "forbidden")) broken_l(tr("YouTube đang từ chối, thử lại sau"));      /* sang bài khác cũng vậy */
    else if (++fails >= FAILS || !advance_l()) broken_l(tr("Không phát được bài này"));
}

static void on_cover_l(const char *path)
{
    FILE *f = fopen(path, "rb");
    cover_id[0] = 0;
    if (f && fread(cover, sizeof(cover), 1, f) == 1) {
        snprintf(cover_id, sizeof(cover_id), "%s", st.track.id);
        covers++;
    }
    if (f) fclose(f);
}

static void on_event_l(const cJSON *e)
{
    const char *name = str(e, "event");
    if (!strcmp(name, "results")) on_results_l(e);
    else if (!strcmp(name, "radio")) on_radio_l(e);
    else if (!strcmp(name, "error")) on_error_l(str(e, "message"));
    if (!st.on || dead || strcmp(str(e, "id"), st.track.id)) return;         /* của bài đã đổi */
    if (!strcmp(name, "started")) {
        fails = 0;
        if (num(e, "seconds")) st.track.seconds = num(e, "seconds");
        cJSON *ask = song_lyrics_ask(&st.track);
        if (ask) send_json_l(ask);
    } else if (!strcmp(name, "position")) { st.at = num(e, "at"); place_l(num(e, "ms")); }
    else if (!strcmp(name, "cover")) on_cover_l(str(e, "path"));
    else if (!strcmp(name, "failed")) on_failed_l(str(e, "reason"));
    else if (!strcmp(name, "ended")) {
        if (st.repeat) open_l(now, 0);
        else if (!advance_l()) starve_l();
    }
}

static void *events_thread(void *arg)
{
    child_t c = *(child_t *)arg;
    free(arg);
    FILE *f = fdopen(c.fd, "r");
    char *line = NULL;
    size_t cap = 0;
    while (f && getline(&line, &cap, f) > 0) {
        cJSON *e = line[0] == '{' ? cJSON_Parse(line) : NULL;
        if (!e) { line[strcspn(line, "\n")] = 0; log_line("%s", line); continue; }
        catalog_event(e);
        song_lyrics_event(e);
        pthread_mutex_lock(&mu);
        on_event_l(e);
        pthread_mutex_unlock(&mu);
        cJSON_Delete(e);
        notify();
    }
    free(line);
    if (f) fclose(f);
    waitpid(c.pid, NULL, 0);
    log_line("nhạc: music-player đã thoát");
    catalog_lost();
    pthread_mutex_lock(&mu);
    close(to_child);
    to_child = -1;
    wanted[0] = 0;
    search_failed_l();
    if (st.on) broken_l(tr("Trình phát nhạc vừa dừng"));
    pthread_mutex_unlock(&mu);
    notify();
    return NULL;
}

/* ---- đưa tiếng ra loa ---- */

static bool may_sound(void)
{
    pthread_mutex_lock(&mu);
    bool ok = playing_l() && !holds;
    pthread_mutex_unlock(&mu);
    return ok;
}

/* false = loa hỏng */
static bool pump(void)
{
    int16_t s[MUSIC_RATE / 50];
    struct pollfd p = { .fd = pcm[0], .events = POLLIN };
    if (poll(&p, 1, 20) <= 0) return true;    /* đang tải: xem lại có phải dừng không */
    ssize_t n = read(pcm[0], s, sizeof(s));
    if (n <= 0) return true;
    if (n % 2 && read(pcm[0], (char *)s + n, 1) == 1) n++;
    speaker_scale(s, (int)n / 2);
    return pcm_out_write(s, (int)n / 2);
}

static void *pcm_thread(void *arg)
{
    (void)arg;
    for (;;) {
        pthread_mutex_lock(&mu);
        while (!playing_l() || holds) pthread_cond_wait(&cv, &mu);
        pthread_mutex_unlock(&mu);
        speaker_wait_free();                  /* chưa nhận loa (sounding) trong lúc chờ: player_hold() của phiên thoại không được kẹt theo */
        pthread_mutex_lock(&mu);
        place_l(ms_l());
        sounding = playing_l() && !holds;
        bool go = sounding;
        pthread_mutex_unlock(&mu);
        if (!go) continue;
        bool ok = pcm_out_open(MUSIC_RATE);
        while (ok && may_sound()) ok = pump();
        pcm_out_abort();
        pcm_out_close();
        pthread_mutex_lock(&mu);
        place_l(ms_l());
        sounding = false;
        pthread_mutex_unlock(&mu);
        notify();
        if (!ok && may_sound()) { log_line("nhạc: loa hỏng, thử lại"); usleep(500000); }
    }
    return NULL;
}

/* ---- lệnh ---- */

void player_start(void (*on_change)(void))
{
    pthread_t t;
    int size = PIPE_BYTES;
    changed = on_change;
    if (socketpair(AF_UNIX, SOCK_STREAM, 0, pcm)) { pcm[0] = -1; return; }     /* không dùng pipe: máy Mac không thu nhỏ được */
    for (int i = 0; i < 2; i++) {
        fcntl(pcm[i], F_SETFD, FD_CLOEXEC);
        setsockopt(pcm[i], SOL_SOCKET, i ? SO_SNDBUF : SO_RCVBUF, &size, sizeof(size));
    }
    if (!pthread_create(&t, NULL, pcm_thread, NULL)) pthread_detach(t);
}

void player_get(player_t *out)
{
    pthread_mutex_lock(&mu);
    *out = st;
    pthread_mutex_unlock(&mu);
}

bool player_cover(uint32_t out[PLAYER_COVER * PLAYER_COVER], unsigned *seen)
{
    pthread_mutex_lock(&mu);
    bool fresh = covers != *seen && st.on && cover_id[0] && !strcmp(cover_id, st.track.id);
    if (fresh) { memcpy(out, cover, sizeof(cover)); *seen = covers; }
    pthread_mutex_unlock(&mu);
    return fresh;
}

void player_search(finder_t who, const char *query)
{
    pthread_mutex_lock(&mu);
    snprintf(finder[who].query, sizeof(finder[who].query), "%s", query);
    finder[who].n = send_l("search", "query", finder[who].query, -1) ? -1 : -2;
    pthread_mutex_unlock(&mu);
}

int player_found(finder_t who, track_t out[PLAYER_FOUND])
{
    pthread_mutex_lock(&mu);
    int n = finder[who].n;
    if (n > 0) memcpy(out, finder[who].found, sizeof(*out) * (size_t)n);
    pthread_mutex_unlock(&mu);
    return n;
}

void player_play(const track_t *t)
{
    pthread_mutex_lock(&mu);
    play_l(t);
    pthread_mutex_unlock(&mu);
    notify();
}

void player_play_list(const track_t *t, int n, int at)
{
    if (n < 1 || n > PLAYER_LIST || at < 0 || at >= n) return;
    pthread_mutex_lock(&mu);
    play_list_l(t, n, at);
    pthread_mutex_unlock(&mu);
    notify();
}

bool player_command(const char *cmd, const char *kind, const char *id)
{
    cJSON *o = cJSON_CreateObject();
    cJSON_AddStringToObject(o, "cmd", cmd);
    if (kind) cJSON_AddStringToObject(o, "kind", kind);
    if (id) cJSON_AddStringToObject(o, "id", id);
    pthread_mutex_lock(&mu);
    bool ok = send_json_l(o);
    pthread_mutex_unlock(&mu);
    return ok;
}

void player_play_query(const char *query)
{
    pthread_mutex_lock(&mu);
    if (st.on && to_child >= 0) send_l("stop", NULL, NULL, -1);
    bool shuffle = st.shuffle, repeat = st.repeat;
    st = (player_t){ .on = true, .shuffle = shuffle, .repeat = repeat };
    queued = now = 0;
    dead = starving = false;
    asked = true;
    wanted[0] = 0;
    utf8_append(wanted, sizeof(wanted), query);
    utf8_append(st.track.title, sizeof(st.track.title), query);
    snprintf(st.track.artist, sizeof(st.track.artist), tr("Đang tìm…"));
    if (!send_l("search", "query", wanted, -1)) { wanted[0] = 0; broken_l(tr("Không chạy được trình phát nhạc")); }
    pthread_mutex_unlock(&mu);
    notify();
}

void player_pause(bool on)
{
    pthread_mutex_lock(&mu);
    if (!on) asked = true;
    if (st.on && on != st.paused) {
        if (!on && dead) { if (queued) { fails = 0; open_l(now, st.at); } }
        else {
            place_l(ms_l());
            st.paused = on;
            if (queued) send_l(on ? "pause" : "resume", NULL, NULL, -1);
        }
    }
    pthread_mutex_unlock(&mu);
    notify();
}

void player_skip(int step)
{
    pthread_mutex_lock(&mu);
    if (st.on && queued) {
        fails = 0;
        asked = true;
        if (step > 0) { if (!advance_l()) starve_l(); }
        else open_l(st.at > 3 || !now ? now : now - 1, 0);
    }
    pthread_mutex_unlock(&mu);
    notify();
}

void player_seek(int at) { player_seek_ms(at * 1000); }

void player_seek_ms(int ms)
{
    pthread_mutex_lock(&mu);
    if (st.on && queued) {
        st.at = ms / 1000;
        place_l(ms);
        if (!dead) {
            cJSON *o = cJSON_CreateObject();
            cJSON_AddStringToObject(o, "cmd", "seek");
            cJSON_AddNumberToObject(o, "at", ms / 1000.0);
            send_json_l(o);
        }
    }
    pthread_mutex_unlock(&mu);
}

int player_ms(void)
{
    pthread_mutex_lock(&mu);
    int ms = ms_l();
    pthread_mutex_unlock(&mu);
    return ms;
}

void player_stop(void)
{
    pthread_mutex_lock(&mu);
    if (st.on && to_child >= 0) send_l("stop", NULL, NULL, -1);
    st.on = starving = false;
    wanted[0] = 0;
    queued = now = 0;
    pthread_mutex_unlock(&mu);
    notify();
}

void player_shuffle(bool on)
{
    pthread_mutex_lock(&mu);
    st.shuffle = on;
    pthread_mutex_unlock(&mu);
}

void player_repeat(bool on)
{
    pthread_mutex_lock(&mu);
    st.repeat = on;
    pthread_mutex_unlock(&mu);
}

void player_hold(hold_t who, bool on)
{
    pthread_mutex_lock(&mu);
    bool was = holds & who;
    if (on) holds |= who; else holds &= ~who;
    if (on && !was && who == HOLD_VOICE) asked = false;
    if (on && !was && sounding) pcm_out_abort();
    while (on && sounding) pthread_cond_wait(&cv, &mu);
    pthread_mutex_unlock(&mu);
    if (on != was) notify();
}

bool player_busy(void)
{
    pthread_mutex_lock(&mu);
    bool b = sounding || (playing_l() && !holds);
    pthread_mutex_unlock(&mu);
    return b;
}

bool player_waiting(void)
{
    pthread_mutex_lock(&mu);
    bool b = playing_l() && holds;
    pthread_mutex_unlock(&mu);
    return b;
}

bool player_requested(void)
{
    pthread_mutex_lock(&mu);
    bool b = playing_l() && holds && asked;
    pthread_mutex_unlock(&mu);
    return b;
}
