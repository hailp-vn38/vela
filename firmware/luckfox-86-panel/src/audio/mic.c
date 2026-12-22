#include "mic.h"
#include "pcm.h"
#include <opus.h>
#include <pthread.h>
#include <string.h>

#define RING 16                               /* ~1 giây; mạng nghẽn lâu hơn thì bỏ gói cũ nhất */

static pthread_mutex_t mu = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t cv = PTHREAD_COND_INITIALIZER;
static uint8_t ring[RING][OPUS_PACKET_MAX];
static int ring_len[RING], head, count;
static bool want, failed, capturing;
static void (*notify)(void);

static bool wanted(void)
{
    pthread_mutex_lock(&mu);
    bool w = want;
    pthread_mutex_unlock(&mu);
    return w;
}

static void push(const uint8_t *pkt, int len)
{
    pthread_mutex_lock(&mu);
    if (want) {
        if (count == RING) { head = (head + 1) % RING; count--; }
        int t = (head + count++) % RING;
        memcpy(ring[t], pkt, (size_t)len);
        ring_len[t] = len;
    }
    pthread_mutex_unlock(&mu);
    notify();
}

static void capture(OpusEncoder *enc)
{
    int16_t pcm[MIC_FRAME];
    uint8_t pkt[OPUS_PACKET_MAX];
    bool ok = pcm_in_open();
    while (ok && wanted()) {
        ok = pcm_in_read(pcm, MIC_FRAME);
        int n = ok ? opus_encode(enc, pcm, MIC_FRAME, pkt, sizeof(pkt)) : 0;
        if (n > 0) push(pkt, n);
    }
    pcm_in_close();
    if (!ok) {
        pthread_mutex_lock(&mu);
        failed = want;
        want = false;
        pthread_mutex_unlock(&mu);
        notify();
    }
}

static void *mic_thread(void *arg)
{
    OpusEncoder *enc = arg;
    for (;;) {
        pthread_mutex_lock(&mu);
        while (!want) pthread_cond_wait(&cv, &mu);
        capturing = true;
        pthread_mutex_unlock(&mu);
        opus_encoder_ctl(enc, OPUS_RESET_STATE);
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

void mic_set(bool on)
{
    pthread_mutex_lock(&mu);
    want = on;
    failed = false;
    count = 0;
    pthread_cond_broadcast(&cv);
    pthread_mutex_unlock(&mu);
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
