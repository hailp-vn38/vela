/* pcm_board.c với aplay/arecord giả: chạy đúng thì đủ dữ liệu, treo thì phải trả về */
#include "pcm.h"
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>

#define CHECK(c) do { if (!(c)) { printf("FAIL %s:%d: %s\n", __FILE__, __LINE__, #c); exit(1); } } while (0)

static char dir[] = "/tmp/pcm_XXXXXX";

static void tool(const char *name, const char *body)
{
    char p[64];
    snprintf(p, sizeof(p), "%s/%s", dir, name);
    FILE *f = fopen(p, "w");
    CHECK(f);
    fprintf(f, "#!/bin/sh\n%s\n", body);
    fclose(f);
    chmod(p, 0755);
}

static double now(void)
{
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (double)t.tv_sec + (double)t.tv_nsec / 1e9;
}

int main(void)
{
    static int16_t s[SPK_FRAME];
    char path[512], out[64];
    struct stat sb;
    signal(SIGPIPE, SIG_IGN);
    CHECK(mkdtemp(dir));
    snprintf(path, sizeof(path), "%s:%s", dir, getenv("PATH"));
    setenv("PATH", path, 1);
    snprintf(out, sizeof(out), "%s/out", dir);
    setenv("OUT", out, 1);

    tool("aplay", "exec cat > $OUT");
    CHECK(pcm_out_open(SPK_RATE));
    for (int i = 0; i < 20; i++) CHECK(pcm_out_write(s, SPK_FRAME));
    pcm_out_close();
    CHECK(!stat(out, &sb) && sb.st_size == 20 * SPK_FRAME * 2);

    tool("aplay", "exec sleep 60");           /* không đọc gì */
    CHECK(pcm_out_open(SPK_RATE));
    double t = now();
    bool ok = true;
    for (int i = 0; i < 20 && ok; i++) ok = pcm_out_write(s, SPK_FRAME);
    CHECK(!ok && now() - t < 4);
    t = now();
    pcm_out_close();                          /* và không chịu thoát */
    CHECK(now() - t < 4);

    CHECK(pcm_out_open(SPK_RATE));
    pcm_out_abort();
    t = now();
    pcm_out_close();
    CHECK(now() - t < 1);

    tool("arecord", "exec cat /dev/zero");
    CHECK(pcm_in_open() && pcm_in_read(s, MIC_FRAME));
    pcm_in_close();
    tool("arecord", "exec sleep 60");
    CHECK(pcm_in_open());
    t = now();
    CHECK(!pcm_in_read(s, MIC_FRAME) && now() - t < 4);
    pcm_in_close();
    puts("pcm_board: ok");
    return 0;
}
