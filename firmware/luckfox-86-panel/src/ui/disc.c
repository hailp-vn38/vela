#include "disc.h"
#include <math.h>

static float cover(float d) { return d < 0 ? 0 : d > 1 ? 1 : d; }

static void mix(float *c, uint32_t rgb, float k)
{
    for (int i = 0; i < 3; i++) c[i] += ((float)(rgb >> (16 - 8 * i) & 255) - c[i]) * k;
}

/* Đường lượn chia đôi nhãn: hai cung Bézier bậc hai nối nhau, x,y tính theo bán kính nhãn */
static float wave(float x)
{
    float t = x > 0 ? 1 - x : -x;
    return (x > 0 ? -0.8f : 0.8f) * t * (1 - t);
}

void disc_render(uint32_t *px, int w, int h, float cx, float cy, float r, uint32_t song, uint32_t accent, int corner)
{
    for (int y = 0; y < h; y++)
        for (int x = 0; x < w; x++) {
            float dx = (float)x + 0.5f - cx, dy = (float)y + 0.5f - cy, d = sqrtf(dx * dx + dy * dy);
            float c[3], in = cover(r - d + 0.5f), half = r * 0.5f;
            c[0] = (float)(song >> 16 & 255); c[1] = (float)(song >> 8 & 255); c[2] = (float)(song & 255);
            mix(c, 0x1a1530, in);
            for (int i = 0; i < 3; i++) mix(c, 0x3a3158, cover(r * 0.009f - fabsf(d - r * (0.88f - 0.12f * (float)i)) + 0.5f));
            if (d < half + 1) {
                float k = cover(half - d + 0.5f), nx = dx / half;
                mix(c, accent, k);
                if (fabsf(nx) < 1) mix(c, song, k * cover(dy - half * wave(nx) + 0.5f));
                mix(c, 0x1a1530, cover(r * 0.07f - d + 0.5f));
            }
            float a = 1, ex = (float)(x - (w - corner)) + 0.5f, ey = (float)(y < h / 2 ? corner - y : y - (h - corner) + 1) - 0.5f;
            if (ex > 0 && ey > 0) a = cover((float)corner - sqrtf(ex * ex + ey * ey) + 0.5f);
            px[y * w + x] = (uint32_t)(a * 255) << 24 | (uint32_t)c[0] << 16 | (uint32_t)c[1] << 8 | (uint32_t)c[2];
        }
}
