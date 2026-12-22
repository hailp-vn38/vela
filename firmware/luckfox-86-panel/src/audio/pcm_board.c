#ifdef APP_BOARD
/* Dùng aplay/arecord có sẵn trên bo thay vì liên kết libasound: binary tĩnh không nạp được
 * plugin ALSA của hệ thống. Đóng stdin của aplay rồi chờ nó thoát = loa đã phát hết. */
#include "pcm.h"
#include "log.h"
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <pthread.h>
#include <signal.h>
#include <stdio.h>
#include <sys/wait.h>
#include <unistd.h>

#define STALL_MS 2000                         /* aplay/arecord im lặng lâu hơn thế này là treo */

typedef struct { pid_t pid; int fd; } child_t;
static child_t out = { 0, -1 }, in = { 0, -1 }, chime = { 0, -1 };
static pthread_mutex_t chime_mu = PTHREAD_MUTEX_INITIALIZER;
static pthread_mutex_t out_mu = PTHREAD_MUTEX_INITIALIZER;   /* pid của aplay: abort chạy ở luồng khác */

/* child_fd = 0: ta ghi vào stdin của tiến trình con; 1: ta đọc stdout của nó */
static child_t spawn(char *const argv[], int child_fd)
{
    child_t c = { 0, -1 };
    int p[2];
    if (pipe2(p, O_CLOEXEC)) return c;       /* CLOEXEC: tiến trình con khác không giữ đầu ghi của aplay */
    int theirs = child_fd ? p[1] : p[0], ours = child_fd ? p[0] : p[1];
    pid_t pid = fork();
    if (pid == 0) {
        dup2(theirs, child_fd);
        int null = open("/dev/null", O_RDWR);
        if (null >= 0) { dup2(null, 2); dup2(null, child_fd ? 0 : 1); }
        signal(SIGPIPE, SIG_DFL);
        execvp(argv[0], argv);
        _exit(127);
    }
    close(theirs);
    if (pid < 0) { close(ours); return c; }
    c.pid = pid; c.fd = ours;
    return c;
}

/* false = treo quá lâu */
static bool wait_fd(int fd, short events, const char *who)
{
    struct pollfd p = { .fd = fd, .events = events };
    int r;
    while ((r = poll(&p, 1, STALL_MS)) < 0 && errno == EINTR) {}
    if (r == 0) log_line("âm thanh: %s không phản hồi", who);
    return r > 0;
}

/* Gọi khi đang giữ chime_mu */
static void chime_stop(void)
{
    if (!chime.pid) return;
    kill(chime.pid, SIGKILL);
    waitpid(chime.pid, NULL, 0);
    chime.pid = 0;
}

void pcm_chime(const int16_t *s, int n)
{
    char *argv[] = { "aplay", "-q", "-t", "raw", "-f", "S16_LE", "-r", "16000", "-c", "1",
                     "--buffer-time=120000", "--period-time=20000", "-", NULL };
    pthread_mutex_lock(&chime_mu);
    chime_stop();
    chime = spawn(argv, 0);
    if (chime.pid) {                          /* pipe chứa 64 KB, vừa cả tiếng nên không phải chờ */
        (void)!write(chime.fd, s, (size_t)n * 2);
        close(chime.fd);
    }
    pthread_mutex_unlock(&chime_mu);
}

bool pcm_out_open(int rate)
{
    char hz[8];
    snprintf(hz, sizeof(hz), "%d", rate);
    pthread_mutex_lock(&chime_mu);
    chime_stop();
    pthread_mutex_unlock(&chime_mu);
    char *argv[] = { "aplay", "-q", "-t", "raw", "-f", "S16_LE", "-r", hz, "-c", "1",
                     "--buffer-time=120000", "--period-time=20000", "-", NULL };
    child_t c = spawn(argv, 0);
    if (c.pid) {
        fcntl(c.fd, F_SETPIPE_SZ, 4096);      /* pipe mặc định 64 KB = trễ thêm ~1,3 giây */
        fcntl(c.fd, F_SETFL, O_NONBLOCK);     /* chờ bằng poll, có hạn */
    }
    pthread_mutex_lock(&out_mu);
    out = c;
    pthread_mutex_unlock(&out_mu);
    return c.pid != 0;
}

bool pcm_out_write(const int16_t *s, int n)
{
    const char *b = (const char *)s;
    size_t left = (size_t)n * 2;
    while (left) {
        if (!wait_fd(out.fd, POLLOUT, "aplay")) return false;
        ssize_t r = write(out.fd, b, left);
        if (r < 0 && (errno == EINTR || errno == EAGAIN)) continue;
        if (r <= 0) return false;
        b += r; left -= (size_t)r;
    }
    return true;
}

void pcm_out_close(void)
{
    if (!out.pid) return;
    close(out.fd);
    for (int ms = 0; ; ms += 10) {            /* phần còn lại trong pipe và bộ đệm chỉ khoảng 0,2 giây */
        siginfo_t si = { 0 };
        if (waitid(P_PID, (id_t)out.pid, &si, WEXITED | WNOWAIT | WNOHANG) < 0 ? errno != EINTR : si.si_pid) break;
        if (ms >= STALL_MS) { log_line("âm thanh: aplay không chịu thoát"); kill(out.pid, SIGKILL); break; }
        usleep(10000);
    }
    pthread_mutex_lock(&out_mu);             /* thu hồi trong khóa: abort không bao giờ kill nhầm pid đã tái dùng */
    waitpid(out.pid, NULL, 0);
    out = (child_t){ 0, -1 };
    pthread_mutex_unlock(&out_mu);
}

void pcm_out_abort(void)
{
    pthread_mutex_lock(&out_mu);
    if (out.pid) kill(out.pid, SIGKILL);
    pthread_mutex_unlock(&out_mu);
}

bool pcm_in_open(void)
{
    char *argv[] = { "arecord", "-q", "-t", "raw", "-f", "S16_LE", "-r", "16000", "-c", "1",
                     "--buffer-time=240000", "--period-time=20000", "-", NULL };
    in = spawn(argv, 1);
    return in.pid != 0;
}

bool pcm_in_read(int16_t *s, int n)
{
    char *b = (char *)s;
    size_t left = (size_t)n * 2;
    while (left) {
        if (!wait_fd(in.fd, POLLIN, "arecord")) return false;
        ssize_t r = read(in.fd, b, left);
        if (r < 0 && errno == EINTR) continue;
        if (r <= 0) return false;
        b += r; left -= (size_t)r;
    }
    return true;
}

void pcm_in_close(void)
{
    if (!in.pid) return;
    kill(in.pid, SIGKILL);
    close(in.fd);
    waitpid(in.pid, NULL, 0);
    in = (child_t){ 0, -1 };
}
#endif
