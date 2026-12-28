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

void disc_render(uint32_t *px, int w, int h, float cx, float cy, float r, uint32_t song, uint32_t accent, int corner, bool clear)
{
    for (int y = 0; y < h; y++)
        for (int x = 0; x < w; x++) {
            float dx = (float)x + 0.5f - cx, dy = (float)y + 0.5f - cy, d = sqrtf(dx * dx + dy * dy);
            float c[3], in = cover(r - d + 0.5f), half = r * 0.5f;
            c[0] = (float)(song >> 16 & 255); c[1] = (float)(song >> 8 & 255); c[2] = (float)(song & 255);
            mix(c, 0x1a1530, clear ? 1 : in);
            for (int i = 0; i < 3; i++) mix(c, 0x3a3158, cover(r * 0.009f - fabsf(d - r * (0.88f - 0.12f * (float)i)) + 0.5f));
            if (d < half + 1) {
                float k = cover(half - d + 0.5f), nx = dx / half;
                mix(c, accent, k);
                if (fabsf(nx) < 1) mix(c, song, k * cover(dy - half * wave(nx) + 0.5f));
                mix(c, 0x1a1530, cover(r * 0.07f - d + 0.5f));
            }
            float a = clear ? in : 1, ex = (float)(x - (w - corner)) + 0.5f, ey = (float)(y < h / 2 ? corner - y : y - (h - corner) + 1) - 0.5f;
            if (ex > 0 && ey > 0) a *= cover((float)corner - sqrtf(ex * ex + ey * ey) + 0.5f);
            px[y * w + x] = (uint32_t)(a * 255) << 24 | (uint32_t)c[0] << 16 | (uint32_t)c[1] << 8 | (uint32_t)c[2];
        }
}

/* Trộn hai điểm, k: 0..256 phần của b */
static uint32_t blend(uint32_t a, uint32_t b, uint32_t k)
{
    uint32_t rb = ((a & 0xff00ff) * (256 - k) + (b & 0xff00ff) * k) >> 8 & 0xff00ff;
    return rb | (((a & 0xff00) * (256 - k) + (b & 0xff00) * k) >> 8 & 0xff00);
}

void disc_label(uint32_t *px, int w, int h, float cx, float cy, float r, const uint32_t *pic, int side, float angle, int pct)
{
    const uint32_t DARK = 0x1a1530, light = (uint32_t)pct * 256 / 100;
    float zoom = (float)side / (2 * r), hole = r * 0.14f, out = r + 1;
    int32_t du = (int32_t)(cosf(angle) * zoom * 65536), dv = (int32_t)(-sinf(angle) * zoom * 65536), max = ((side - 1) << 16) - 1;
    for (int y = (int)fmaxf(0, cy - out); y < h && (float)y < cy + out; y++) {
        float dy = (float)y + 0.5f - cy, wide = sqrtf(fmaxf(0, out * out - dy * dy));
        int from = (int)fmaxf(0, cx - wide), to = (int)fminf((float)w, cx + wide);
        float dx = (float)from + 0.5f - cx, mid = (float)side / 2 - 0.5f;
        int32_t u = (int32_t)((mid + (dx * cosf(angle) + dy * sinf(angle)) * zoom) * 65536);
        int32_t v = (int32_t)((mid + (dy * cosf(angle) - dx * sinf(angle)) * zoom) * 65536);
        for (int x = from; x < to; x++, dx++, u += du, v += dv) {
            int32_t a = u < 0 ? 0 : u > max ? max : u, b = v < 0 ? 0 : v > max ? max : v;
            const uint32_t *s = pic + (b >> 16) * side + (a >> 16);
            uint32_t ka = (uint32_t)a >> 8 & 255, kb = (uint32_t)b >> 8 & 255;
            uint32_t c = blend(blend(s[0], s[1], ka), blend(s[side], s[side + 1], ka), kb);
            if (light < 256) c = blend(0, c, light);
            float d2 = dx * dx + dy * dy;
            if (d2 > (r - 1) * (r - 1) || d2 < (hole + 1) * (hole + 1)) {      /* mép ngoài và lỗ giữa */
                float d = sqrtf(d2);
                c = blend(DARK, c, (uint32_t)(256 * cover(r - d + 0.5f) * cover(d - hole + 0.5f)));
            }
            px[y * w + x] = 0xff000000 | c;
        }
    }
}

void disc_scale(uint32_t *out, int to, const uint32_t *pic, int from)
{
    for (int y = 0; y < to; y++)
        for (int x = 0; x < to; x++) {
            uint32_t u = (uint32_t)(((2 * x + 1) * from * 128) / to - 128), v = (uint32_t)(((2 * y + 1) * from * 128) / to - 128);      /* 1/256 điểm */
            const uint32_t *s = pic + (v >> 8) * (uint32_t)from + (u >> 8);
            *out++ = 0xff000000 | blend(blend(s[0], s[1], u & 255), blend(s[from], s[from + 1], u & 255), v & 255);
        }
}
