#include "orb.h"
#include <math.h>
#include <stdbool.h>

#define HALF (ORB_SIZE / 2)
#define ANGLES 256
#define COLS 129                              /* số cột tra độ cao sóng trong quả cầu */

static uint8_t angle[ORB_SIZE * ORB_SIZE];    /* góc và khoảng cách tới tâm của từng điểm: tính một lần */
static uint16_t dist[ORB_SIZE * ORB_SIZE];    /* 1/64 px */

static void init(void)
{
    static bool done;
    if (done) return;
    done = true;
    for (int y = 0; y < ORB_SIZE; y++)
        for (int x = 0; x < ORB_SIZE; x++) {
            float dx = (float)(x - HALF) + 0.5f, dy = (float)(y - HALF) + 0.5f;
            angle[y * ORB_SIZE + x] = (uint8_t)(int)lroundf(atan2f(dy, dx) * (ANGLES / 6.2831853f));
            dist[y * ORB_SIZE + x] = (uint16_t)(sqrtf(dx * dx + dy * dy) * 64);
        }
}

static float cover(float d) { return d < 0 ? 0 : d > 1 ? 1 : d; }

static void ring(float *out, float r, float w, float f, float p)
{
    for (int i = 0; i < ANGLES; i++) {
        float a = (float)i * (6.2831853f / ANGLES);
        out[i] = r + w * sinf(a * f + p) * sinf(a * 2 - p * 0.7f) + 0.5f;
    }
}

static void mix(float *c, uint32_t rgb, float k)
{
    for (int i = 0; i < 3; i++) c[i] += ((float)(rgb >> (16 - 8 * i) & 255) - c[i]) * k;
}

void orb_render(uint32_t *px, float up, float amp, float ph, float tilt, uint32_t a, uint32_t b)
{
    static const struct { float h, v, g; } BAND[4] = { { -0.22f, 1, 1 }, { 0.08f, -1.4f, 0.85f }, { 0.36f, 1.7f, 0.7f }, { 0.64f, -1.1f, 0.55f } };
    const uint32_t color[4] = { b, 0xfff3e2, 0x6a3f9c, 0x1a1530 };
    const float fade[3] = { 0.13f, 0.24f, 0.45f * up }, r = 26 + 22 * up, cs = cosf(tilt), sn = sinf(tilt);
    float halo[3][ANGLES], wave[4][COLS];
    init();
    ring(halo[0], r + (26 + 14 * amp) * up, 10 * amp, 5, ph);
    ring(halo[1], r + (14 + 10 * amp) * up, 8 * amp, 4, -ph);
    ring(halo[2], r + (5 + 6 * amp) * up, 5 * amp, 3, ph * 1.3f);
    for (int j = 0; j < 4; j++)
        for (int i = 0; i < COLS; i++) {
            float x = (float)i * (2.0f / (COLS - 1)) - 1;
            wave[j][i] = r * (BAND[j].h + (0.07f + 0.4f * amp) * BAND[j].g * sinf(x * 2.3f + ph * BAND[j].v * 1.6f)
                              + (0.03f + 0.12f * amp) * sinf(x * 4.1f - ph * BAND[j].v));
        }
    for (int n = 0; n < ORB_SIZE * ORB_SIZE; n++) {
        float d = (float)dist[n] * (1 / 64.0f), clear = 1;
        for (int j = 0; j < 3; j++) clear *= 1 - fade[j] * cover(halo[j][angle[n]] - d);
        if (clear >= 1) { px[n] = 0; continue; }
        float in = cover(r - d + 0.5f);
        if (in <= 0) { px[n] = (uint32_t)((1 - clear) * 255) << 24 | a; continue; }
        float dx = (float)(n % ORB_SIZE - HALF) + 0.5f, dy = (float)(n / ORB_SIZE - HALF) + 0.5f;
        float x = dx * cs + dy * sn, y = dy * cs - dx * sn;
        int col = (int)((x / r + 1) * ((COLS - 1) / 2.0f) + 0.5f);
        col = col < 0 ? 0 : col >= COLS ? COLS - 1 : col;
        float c[3] = { (float)(a >> 16 & 255), (float)(a >> 8 & 255), (float)(a & 255) };
        for (int j = 0; j < 4; j++) {
            float k = cover(y - wave[j][col] + 0.5f);
            if (k > 0) mix(c, color[j], k * in);
        }
        px[n] = (uint32_t)((1 - clear * (1 - in)) * 255) << 24 | (uint32_t)c[0] << 16 | (uint32_t)c[1] << 8 | (uint32_t)c[2];
    }
}
