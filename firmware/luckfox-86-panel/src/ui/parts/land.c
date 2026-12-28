#include "land.h"
#include <string.h>

extern const unsigned char house_data[], stork_data[];
extern const size_t house_size, stork_size;

/* cùng số với bảng RB trong man-theo-canh.html */
static const land_t LAND[SCENES] = {
    [SCENE_DAY] = { 0xffffff, { 0x0d5f6b, 0x176f79, 0x20777e, 0x2a8286 }, 0xffe07a,
        { 0xb5da62, 0x9ccd55, 0x83bd4a, 0x6aac42, 0x2f7a3c, 0x266a36, 0x1d5930, 0x164a30 }, 0x2c6b35, 0x8fd6cf, 0xe4f7ea, 0xf2cf5b, 4 },
    [SCENE_WET] = { 0xffffff, { 0x2d4650, 0x3a5560, 0x49656f, 0x56717a }, 0xc4d0cc,
        { 0xa9c6a0, 0x97b88f, 0x84a97e, 0x729a6f, 0x3f6a53, 0x355b49, 0x2a4b3f, 0x1f3c34 }, 0x28483c, 0x93b3b8, 0xd3e2e2, 0xd9c57c, 4 },
    [SCENE_DUSK] = { 0xfff3e2, { 0x5a2230, 0x7a2f33, 0x9a4035, 0xb04e36 }, 0xffc65c,
        { 0xf7cb5e, 0xf0b944, 0xe5a63c, 0xd79434, 0x8a452c, 0x743629, 0x5a2828, 0x451d28 }, 0x7a4320, 0xf08a55, 0xffe0a0, 0xffe08a, 4 },
    [SCENE_NIGHT] = { 0xdcefe6, { 0x06120f, 0x0a1c18, 0x0f2822, 0x16352d }, 0xefe9c8,
        { 0x316849, 0x2b5e43, 0x25533c, 0x204935, 0x1b3f2f, 0x163528, 0x112b21, 0x0d221b }, 0x0c211a, 0x2f5f66, 0xa9c9c0, 0xc9a94e, 0 },
};

bool land_on(void) { return theme_get() == THEME_TERRACE; }
const land_t *land_of(scene_t s) { return &LAND[s]; }
const land_t *land(void) { return &LAND[scene_screen()]; }
uint32_t land_ink(const land_t *c, int tier) { return tier < c->light ? LAND_DARK : c->ink; }
uint32_t land_wet(const land_t *c) { return c == &LAND[SCENE_NIGHT] ? 0xcfe9e4 : 0x0d3b3f; }

void land_rect(lv_layer_t *l, int x, int y, int w, int h, int radius, uint32_t color)
{
    lv_draw_rect_dsc_t d;
    lv_draw_rect_dsc_init(&d);
    d.bg_color = lv_color_hex(color);
    d.radius = radius;
    lv_area_t a = { x, y, x + w - 1, y + h - 1 };
    if (w > 0 && h > 0) lv_draw_rect(l, &d, &a);
}

void land_disc(lv_layer_t *l, int x, int y, int r, uint32_t color) { land_rect(l, x - r, y - r, 2 * r, 2 * r, LV_RADIUS_CIRCLE, color); }

void land_sun(lv_layer_t *l, const land_t *c, int x, int y, int pct)
{
    static const int R[3] = { 430, 300, 185 };
    for (int i = 0; i < 3; i++) land_disc(l, x, y, R[i] * pct / 100, c->sky[i + 1]);
    land_disc(l, x, y, 66 * pct / 100, c->sun);
}

/* ---- mép bậc: đường cong dài như bờ ruộng ---- */

static uint8_t strip[2][2][LAND_EDGE][720];   /* theo pha, rồi phần đất và đường bờ */

static void make_strips(void)
{
    static const float P[7][2] = { { -10, -4.2f }, { 120, 7 }, { 210, 7 }, { 340, 0 }, { 470, -7 }, { 600, -7 }, { 730, 2.8f } };
    static float y[720];
    for (int s = 0; s < 2; s++)
        for (int k = 0; k <= 2000; k++) {
            const float (*p)[2] = &P[s * 3];
            float t = (float)k / 2000, u = 1 - t, w[4] = { u * u * u, 3 * u * u * t, 3 * u * t * t, t * t * t }, x = 0, v = 0;
            for (int i = 0; i < 4; i++) { x += w[i] * p[i][0]; v += w[i] * p[i][1]; }
            if (x >= 0 && x < 720) y[(int)x] = v;
        }
    for (int i = 0; i < 2; i++)
        for (int x = 0; x < 720; x++)
            for (int r = 0; r < LAND_EDGE; r++) {
                float d = (float)r + 0.5f - LAND_EDGE / 2 - (i ? -y[x] : y[x]);           /* xuống dưới mép bao xa */
                strip[i][0][r][x] = (uint8_t)(255 * LV_CLAMP(0.0f, d + 0.5f, 1.0f));
                strip[i][1][r][x] = (uint8_t)(255 * LV_CLAMP(0.0f, 3 - LV_ABS(d), 1.0f));
            }
}

const lv_image_dsc_t *land_strip(int i, bool line)
{
#define STRIP(i, k) { .header = { .magic = LV_IMAGE_HEADER_MAGIC, .cf = LV_COLOR_FORMAT_A8, .w = 720, .h = LAND_EDGE, .stride = 720 }, .data_size = 720 * LAND_EDGE, .data = strip[i][k][0] }
    static const lv_image_dsc_t DSC[2][2] = { { STRIP(0, 0), STRIP(0, 1) }, { STRIP(1, 0), STRIP(1, 1) } };
    if (!strip[0][0][LAND_EDGE - 1][0]) make_strips();
    return &DSC[i & 1][line];
}

void land_edge(lv_layer_t *l, int x, int y, int i, uint32_t fill, uint32_t bank)
{
    lv_draw_image_dsc_t d;
    lv_draw_image_dsc_init(&d);
    d.recolor_opa = LV_OPA_COVER;
    lv_area_t a = { x, y - LAND_EDGE / 2, x + 719, y + LAND_EDGE / 2 - 1 };
    for (int k = 0; k < 2; k++) {
        d.src = land_strip(i, k);
        d.recolor = lv_color_hex(k ? bank : fill);
        lv_draw_image(l, &d, &a);
    }
}

void land_tier(lv_layer_t *l, const land_t *c, int y, int i, uint32_t fill)
{
    land_rect(l, 0, y + LAND_EDGE / 2, 720, 720 - y - LAND_EDGE / 2, 0, fill);
    land_edge(l, 0, y, i, fill, c->bank);
}

/* ---- hình nhỏ ---- */

void land_glint(lv_layer_t *l, const land_t *c, int x, int y, int w) { land_rect(l, x, y, w, 5, 2, scene_mix(c->water, c->glint, 70)); }

/* Ảnh nhỏ, giải nén một lần rồi giữ luôn */
static void picture(lv_layer_t *l, lv_draw_buf_t **buf, const unsigned char *png, size_t size, int x, int y, int pct)
{
    if (!*buf) *buf = scene_decode(png, size, true);
    if (!*buf) return;
    lv_draw_image_dsc_t d;
    lv_draw_image_dsc_init(&d);
    d.src = *buf;
    d.scale_x = d.scale_y = LV_SCALE_NONE * pct / 100;
    lv_area_t a = { x, y, x + (*buf)->header.w - 1, y + (*buf)->header.h - 1 };
    lv_draw_image(l, &d, &a);
}

void land_house(lv_layer_t *l, int x, int y, int pct)
{
    static lv_draw_buf_t *buf;
    picture(l, &buf, house_data, house_size, x, y, pct);
}

void land_stork(lv_layer_t *l, int x, int y, int pct)
{
    static lv_draw_buf_t *buf;
    picture(l, &buf, stork_data, stork_size, x - 58 * pct / 100, y - 123 * pct / 100, pct);
}

void land_reeds(lv_layer_t *l, int x, int y, int n, int step, uint32_t color)
{
    lv_draw_line_dsc_t d;
    lv_draw_line_dsc_init(&d);
    d.color = lv_color_hex(color);
    d.width = 4;
    d.round_start = d.round_end = 1;
    for (int i = 0; i < n; i++, x += step)
        for (int k = -1; k < 2; k++) {
            d.p1 = (lv_point_precise_t){ x, y };
            d.p2 = (lv_point_precise_t){ x + k * step / 6, y - (k ? step * 36 / 100 : step * 46 / 100) };
            lv_draw_line(l, &d);
        }
}

void land_rain(lv_layer_t *l, const land_t *c)
{
    if (c != &LAND[SCENE_WET]) return;
    lv_draw_line_dsc_t d;
    lv_draw_line_dsc_init(&d);
    d.color = lv_color_hex(0xe3eeee);
    d.opa = LV_OPA_50;
    d.width = 3;
    d.round_start = d.round_end = 1;
    for (int i = 0; i < 26; i++) {
        int x = i * 689 % 740, y = i * 101 % 330;             /* cặp số cho các giọt cách nhau xa nhất */
        d.p1 = (lv_point_precise_t){ x, y };
        d.p2 = (lv_point_precise_t){ x - 5, y + 23 };
        lv_draw_line(l, &d);
    }
}
