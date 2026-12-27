#include "speaker.h"
#include "pcm.h"
#include "mic.h"
#include "storage.h"
#include <opus.h>
#include <pthread.h>
#include <stdatomic.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

#define RING 64                               /* ~3,8 giây */
#define PREBUFFER 3                           /* gom 180 ms trước khi phát để chịu được mạng rung */

static pthread_mutex_t mu = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t cv = PTHREAD_COND_INITIALIZER;
static uint8_t ring[RING][OPUS_PACKET_MAX];
static int ring_len[RING], head, count;
static bool ended = true, playing;
static unsigned generation;                   /* tăng khi abort: luồng phát bỏ gói đang cầm */
static atomic_int volume = -1, level;
static void (*done)(void);

#define RISE_MIN 30                           /* báo thức phải nghe được dù loa để nhỏ */
static atomic_int rise_ms;
static _Atomic int64_t rise_from;

static int64_t now_ms(void)
{
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (int64_t)t.tv_sec * 1000 + t.tv_nsec / 1000000;
}

void speaker_rise(int ms) { rise_from = now_ms(); rise_ms = ms; }

void speaker_scale(int16_t *s, int n)
{
    int v = speaker_volume() * 10, ms = rise_ms;        /* phần nghìn */
    if (ms) {
        int64_t gone = now_ms() - rise_from;
        if (v < RISE_MIN * 10) v = RISE_MIN * 10;
        if (gone < ms) v = 20 + (int)((v - 20) * gone / ms);
    }
    for (int i = 0; i < n; i++) s[i] = (int16_t)(s[i] * v / 1000);
}

/* Lấy gói kế tiếp của lượt gen. 0 = hết lượt hoặc bị ngắt */
static int next_packet(unsigned gen, uint8_t *pkt)
{
    int n = 0;
    pthread_mutex_lock(&mu);
    while (gen == generation && !count && !ended) pthread_cond_wait(&cv, &mu);
    if (gen == generation && count) {
        n = ring_len[head];
        memcpy(pkt, ring[head], (size_t)n);
        head = (head + 1) % RING;
        count--;
        pthread_cond_broadcast(&cv);
    }
    pthread_mutex_unlock(&mu);
    return n;
}

static void play_turn(OpusDecoder *dec, unsigned gen)
{
    uint8_t pkt[OPUS_PACKET_MAX];
    int16_t pcm[SPK_FRAME * 2];               /* Opus cho phép tới 120 ms mỗi gói */
    opus_decoder_ctl(dec, OPUS_RESET_STATE);
    mic_wait_closed();                        /* I2S của bo dùng chung xung nhịp: 16 kHz và 24 kHz không mở cùng lúc được */
    bool ok = pcm_out_open(SPK_RATE);
    for (int n; (n = next_packet(gen, pkt)) > 0; ) {
        int s = opus_decode(dec, pkt, n, pcm, SPK_FRAME * 2, 0);
        if (s <= 0 || !ok) continue;          /* loa hỏng: vẫn rút hết hàng đợi để phiên không kẹt */
        level = pcm_level(pcm, s);            /* trước khi chỉnh âm lượng */
        speaker_scale(pcm, s);
        ok = pcm_out_write(pcm, s);
    }
    pcm_out_close();
    level = 0;
}

static void *speaker_thread(void *arg)
{
    OpusDecoder *dec = arg;
    for (;;) {
        pthread_mutex_lock(&mu);
        while (count < PREBUFFER && !(ended && count)) pthread_cond_wait(&cv, &mu);
        playing = true;
        unsigned gen = generation;
        pthread_mutex_unlock(&mu);
        play_turn(dec, gen);
        pthread_mutex_lock(&mu);
        playing = false;
        pthread_mutex_unlock(&mu);
        done();
    }
    return NULL;
}

void speaker_start(void (*on_done)(void))
{
    done = on_done;
    speaker_volume();
    int err;
    OpusDecoder *dec = opus_decoder_create(SPK_RATE, 1, &err);
    if (!dec) return;
    pthread_t t;
    pthread_attr_t a;
    pthread_attr_init(&a);
    pthread_attr_setstacksize(&a, 512 * 1024);
    pthread_create(&t, &a, speaker_thread, dec);
    pthread_attr_destroy(&a);
}

void speaker_push(const uint8_t *pkt, int len)
{
    if (len <= 0 || len > OPUS_PACKET_MAX) return;
    pthread_mutex_lock(&mu);
    while (count == RING) pthread_cond_wait(&cv, &mu);
    int t = (head + count++) % RING;
    memcpy(ring[t], pkt, (size_t)len);
    ring_len[t] = len;
    ended = false;
    pthread_cond_broadcast(&cv);
    pthread_mutex_unlock(&mu);
}

void speaker_end(void)
{
    pthread_mutex_lock(&mu);
    ended = true;
    pthread_cond_broadcast(&cv);
    pthread_mutex_unlock(&mu);
}

void speaker_abort(void)
{
    pthread_mutex_lock(&mu);
    count = 0;
    ended = true;
    generation++;
    pthread_cond_broadcast(&cv);
    pthread_mutex_unlock(&mu);
    pcm_out_abort();
}

bool speaker_idle(void)
{
    pthread_mutex_lock(&mu);
    bool idle = !playing && !count;
    pthread_mutex_unlock(&mu);
    return idle;
}

void speaker_wait_free(void)
{
    mic_wait_closed();
    while (!speaker_idle()) usleep(20000);
}

int speaker_level(void) { return level; }

int speaker_volume(void)
{
    if (volume < 0) {
        int v = store_get_int("volume", 60);
        volume = v < 0 ? 0 : v > 100 ? 100 : v;
    }
    return volume;
}

void speaker_set_volume(int pct, bool save)
{
    volume = pct < 0 ? 0 : pct > 100 ? 100 : pct;
    if (save) store_set_int("volume", volume);
}
