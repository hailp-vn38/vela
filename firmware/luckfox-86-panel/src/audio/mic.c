#include "mic.h"
#include "pcm.h"
#include "wake_word.h"
#include <math.h>
#include <opus.h>
#include <pthread.h>
#include <stdatomic.h>
#include <string.h>

#define SPEECH_LEVEL 40                       /* khoảng -34 dB; chưa chỉnh theo micro của bo */
#define SPEECH_FRAMES 3
#define RING 84                               /* ~5 giây, đủ cho lúc kết nối sau từ đánh thức; đầy thì bỏ gói cũ nhất */

static pthread_mutex_t mu = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t cv = PTHREAD_COND_INITIALIZER;
static uint8_t ring[RING][OPUS_PACKET_MAX];
static int ring_len[RING], head, count, spoken;       /* spoken: số khung to kể từ MIC_SEND */
static mic_mode_t mode;
static bool woken, failed, capturing;
static atomic_int level;
static void (*notify)(void);

int pcm_level(const int16_t *s, int n)
{
    float sum = 1;
    for (int i = 0; i < n; i++) sum += (float)s[i] * s[i];
    float db = 10 * log10f(sum / (float)n) - 90;                      /* so với mức lớn nhất */
    return db < -50 ? 0 : db > -10 ? 100 : (int)((db + 50) * 2.5f);
}

int mic_level(void) { return level; }

static mic_mode_t current(void)
{
    pthread_mutex_lock(&mu);
    mic_mode_t m = mode;
    pthread_mutex_unlock(&mu);
    return m;
}

static void woke_up(void)
{
    pthread_mutex_lock(&mu);
    if (mode == MIC_WAKE) { mode = MIC_SEND; woken = true; spoken = 0; }
    pthread_mutex_unlock(&mu);
    notify();
}

static void push(const uint8_t *pkt, int len)
{
    pthread_mutex_lock(&mu);
    if (mode == MIC_SEND) {
        if (count == RING) { head = (head + 1) % RING; count--; }
        int t = (head + count++) % RING;
        memcpy(ring[t], pkt, (size_t)len);
        ring_len[t] = len;
        spoken += level >= SPEECH_LEVEL;
    }
    pthread_mutex_unlock(&mu);
    notify();
}

static void capture(OpusEncoder *enc)
{
    int16_t pcm[MIC_FRAME];
    uint8_t pkt[OPUS_PACKET_MAX];
    bool ok = pcm_in_open();
    mic_mode_t m, last = MIC_OFF;
    while (ok && (m = current()) != MIC_OFF) {
        if (m != last && m == MIC_WAKE) wake_word_reset();
        if (m != last && m == MIC_SEND) opus_encoder_ctl(enc, OPUS_RESET_STATE);
        last = m;
        ok = pcm_in_read(pcm, MIC_FRAME);
        if (!ok) break;
        if (m == MIC_WAKE) {
            if (wake_word_feed(pcm, MIC_FRAME)) woke_up();
            continue;
        }
        level = pcm_level(pcm, MIC_FRAME);
        int n = opus_encode(enc, pcm, MIC_FRAME, pkt, sizeof(pkt));
        if (n > 0) push(pkt, n);
    }
    pcm_in_close();
    level = 0;
    if (!ok) {
        pthread_mutex_lock(&mu);
        failed = mode != MIC_OFF;
        mode = MIC_OFF;
        pthread_mutex_unlock(&mu);
        notify();
    }
}

static void *mic_thread(void *arg)
{
    OpusEncoder *enc = arg;
    for (;;) {
        pthread_mutex_lock(&mu);
        while (mode == MIC_OFF) pthread_cond_wait(&cv, &mu);
        capturing = true;
        pthread_mutex_unlock(&mu);
        capture(enc);
        pthread_mutex_lock(&mu);
        capturing = false;
        pthread_cond_broadcast(&cv);
        pthread_mutex_unlock(&mu);
    }
    return NULL;
}

void mic_start(void (*on_packet)(void))
{
    notify = on_packet;
    int err;
    OpusEncoder *enc = opus_encoder_create(MIC_RATE, 1, OPUS_APPLICATION_VOIP, &err);
    if (!enc) { failed = true; return; }
    opus_encoder_ctl(enc, OPUS_SET_BITRATE(24000));
    opus_encoder_ctl(enc, OPUS_SET_COMPLEXITY(3));       /* 1 nhân Cortex-A7 còn phải vẽ giao diện */
    pthread_t t;
    pthread_attr_t a;
    pthread_attr_init(&a);
    pthread_attr_setstacksize(&a, 512 * 1024);           /* Opus dùng nhiều stack */
    pthread_create(&t, &a, mic_thread, enc);
    pthread_attr_destroy(&a);
}

void mic_set(mic_mode_t m)
{
    pthread_mutex_lock(&mu);
    if (m != mode) count = spoken = 0;
    if (m != MIC_SEND) woken = false;
    mode = m;
    failed = false;
    pthread_cond_broadcast(&cv);
    pthread_mutex_unlock(&mu);
}

bool mic_woken(void)
{
    pthread_mutex_lock(&mu);
    bool w = woken;
    pthread_mutex_unlock(&mu);
    return w;
}

bool mic_spoken(void)
{
    pthread_mutex_lock(&mu);
    bool s = spoken >= SPEECH_FRAMES;
    pthread_mutex_unlock(&mu);
    return s;
}

void mic_wait_closed(void)
{
    pthread_mutex_lock(&mu);
    while (capturing) pthread_cond_wait(&cv, &mu);
    pthread_mutex_unlock(&mu);
}

int mic_take(uint8_t *pkt)
{
    pthread_mutex_lock(&mu);
    int n = failed ? -1 : 0;
    if (count) {
        n = ring_len[head];
        memcpy(pkt, ring[head], (size_t)n);
        head = (head + 1) % RING;
        count--;
    }
    pthread_mutex_unlock(&mu);
    return n;
}
