/* Chạy model thật. Không tham số: tự kiểm tra với tests/wav/alexa.wav.
 * Có tham số: in thời điểm phát hiện trong từng file WAV 16 kHz mono S16. */
#include "wake_word.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#define FRAME 960
#define SECOND 16000

static int feed(const int16_t *s, int n, int *first)
{
    int hits = 0;
    for (int i = 0; i + FRAME <= n; i += FRAME)
        if (wake_word_feed(s + i, FRAME)) {
            if (!hits++) *first = i + FRAME;
            wake_word_reset();
        }
    return hits;
}

static int16_t *load(const char *path, int *n)
{
    FILE *f = fopen(path, "rb");
    if (!f) { perror(path); exit(1); }
    fseek(f, 0, SEEK_END);
    long bytes = ftell(f) - 44;
    fseek(f, 44, SEEK_SET);
    /* 1,5 giây im lặng trước (qua thời gian chờ sau reset) và 1 giây sau */
    int pre = SECOND * 3 / 2, len = (int)(bytes / 2);
    *n = pre + len + SECOND;
    int16_t *s = calloc((size_t)*n, 2);
    if (fread(s + pre, 2, (size_t)len, f) != (size_t)len) { perror(path); exit(1); }
    fclose(f);
    return s;
}

static int run(const char *path)
{
    int n, first = 0;
    int16_t *s = load(path, &n);
    wake_word_reset();
    clock_t t = clock();
    int hits = feed(s, n, &first);
    double cpu = (double)(clock() - t) / CLOCKS_PER_SEC;
    printf("%s: %d lần, lần đầu ở %.2f s, CPU %.1f%%\n", path, hits, (first - SECOND * 1.5) / SECOND, 100 * cpu * SECOND / n);
    free(s);
    return hits;
}

int main(int argc, char **argv)
{
    if (!wake_word_init()) { puts("FAIL: không nạp được model"); return 1; }
    for (int i = 1; i < argc; i++) run(argv[i]);
    if (argc > 1) return 0;
    if (run("tests/wav/alexa.wav") != 1) { puts("FAIL: phải nghe thấy đúng một lần"); return 1; }

    static int16_t noise[SECOND * 20];
    int first;
    for (int i = 0; i < SECOND * 20; i++) noise[i] = (int16_t)(rand() % 4000 - 2000);
    wake_word_reset();
    if (feed(noise, SECOND * 20, &first)) { puts("FAIL: tiếng ồn không được kích hoạt"); return 1; }
    puts("wake_word: ok");
    return 0;
}
