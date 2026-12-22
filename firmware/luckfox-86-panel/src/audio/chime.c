/* Tính theo mẫu "Ting" trong docs/giao-dien/tieng-ting.html */
#include "chime.h"
#include "pcm.h"
#include "speaker.h"
#include <math.h>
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

void chime_play(void)
{
    static float peak;
    static int16_t pcm[LENGTH];
    if (!speaker_volume()) return;
    if (peak == 0) for (int i = 0; i < LENGTH; i++) peak = fmaxf(peak, fabsf(wave_at(i)));
    float gain = 16384 / peak * (float)speaker_volume() / 100;
    for (int i = 0; i < LENGTH; i++) pcm[i] = (int16_t)(wave_at(i) * gain);
    pcm_chime(pcm, LENGTH);
}
