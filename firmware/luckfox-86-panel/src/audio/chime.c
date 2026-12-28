/* Tính theo mẫu "Ting" trong docs/giao-dien/tieng-ting.html */
#include "chime.h"
#include "pcm.h"
#include "quiet.h"
#include "speaker.h"
#include "storage.h"
#include <math.h>
#include <stdatomic.h>
#include <stdint.h>

#define LENGTH (MIC_RATE * 42 / 100)
#define PITCH 1319                            /* nốt Mi */
#define FADE (MIC_RATE * 3 / 100)

static float wave_at(int i)
{
    static const struct { float ratio, loud, decay; } TONE[] = { { 1, 1, 0.085f }, { 2.76f, 0.32f, 0.038f }, { 5.4f, 0.1f, 0.017f } };
    float t = (float)i / MIC_RATE, sum = 0;
    for (int k = 0; k < 3; k++) sum += TONE[k].loud * expf(-t / TONE[k].decay) * sinf(6.2831853f * PITCH * TONE[k].ratio * t);
    return sum * fminf(1, t / 0.002f) * fminf(1, (float)(LENGTH - 1 - i) / FADE);
}

static atomic_int enabled = -1;               /* -1 = chưa đọc; luồng phiên và luồng giao diện cùng dùng */

bool chime_enabled(void)
{
    if (enabled < 0) enabled = store_get_int("chime", 1) != 0;
    return enabled;
}

void chime_set(bool on) { enabled = on; store_set_int("chime", on); }

void chime_play(void)
{
    static float peak;
    static int16_t pcm[LENGTH];
    if (!speaker_volume() || !chime_enabled() || quiet_on()) return;
    if (peak == 0) for (int i = 0; i < LENGTH; i++) peak = fmaxf(peak, fabsf(wave_at(i)));
    float gain = 16384 / peak * (float)speaker_volume() / 100;
    for (int i = 0; i < LENGTH; i++) pcm[i] = (int16_t)(wave_at(i) * gain);
    pcm_chime(pcm, LENGTH);
}

#define RING_LENGTH (MIC_RATE * 9 / 10)
#define RING_MIN 30

void chime_ring(void)
{
    static const struct { float pitch, at; } NOTE[] = { { 1047, 0 }, { 1319, 0.15f }, { 1568, 0.3f } };        /* Đô, Mi, Son */
    static int16_t wave[RING_LENGTH], pcm[RING_LENGTH];
    static int ready;
    if (!ready) {
        for (int i = 0; i < RING_LENGTH; i++) {
            float sum = 0;
            for (int k = 0; k < 3; k++) {
                float t = (float)i / MIC_RATE - NOTE[k].at;
                if (t < 0) continue;
                sum += fminf(1, t / 0.002f) * expf(-t / 0.18f) * (sinf(6.2831853f * NOTE[k].pitch * t) + 0.25f * sinf(6.2831853f * 2.76f * NOTE[k].pitch * t));
            }
            wave[i] = (int16_t)(9000 * sum * fminf(1, (float)(RING_LENGTH - 1 - i) / FADE));      /* tổng ba nốt dưới 3 lần 1,25 */
        }
        ready = 1;
    }
    int volume = speaker_volume() < RING_MIN ? RING_MIN : speaker_volume();
    for (int i = 0; i < RING_LENGTH; i++) pcm[i] = (int16_t)(wave[i] * volume / 100);
    pcm_chime(pcm, RING_LENGTH);
}
