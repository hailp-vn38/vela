#include "glass.h"
#include "scene.h"
#include "src/misc/lv_area_private.h"
#include <math.h>
#include <string.h>

#define SIDE 720
#define SMALL 180                             /* ảnh mờ thu nhỏ 4 lần: đằng nào cũng nhòe */
#define SUB 4                                 /* mỗi dòng chia 4 để mép xiên mịn */
#define HOME_TOP 424                          /* màn chính chỉ có ô từ đây xuống */
#define HOME_H 272
#define TINT 0x121826

typedef struct {
    lv_obj_t *img;
    const lv_draw_buf_t *sharp;
    lv_draw_buf_t *pane;                      /* cảnh đã có các tấm kính, từ dòng top trở xuống */
    uint16_t *frost;                          /* SMALL x SMALL x 3, giá trị 0..255 nhân 64 */
    int top;
    unsigned rev;
} page_t;

typedef struct {
    glass_page_t page;
    uint32_t accent;
    bool full;
    int roof, arg;
    glass_edge_t edge;                        /* NULL: chữ nhật bo góc */
    unsigned rev;                             /* đã vẽ cho lượt nào của trang; 0: chưa */
} spec_t;

static page_t page[GLASS_PAGES] = { [GLASS_HOME] = { .top = HOME_TOP } };
static float left[SIDE * SUB], right[SIDE * SUB];

bool glass_on(void) { return theme_get() == THEME_CITY; }
lv_color_t glass_ink(uint32_t plain) { return lv_color_hex(glass_on() ? 0xffffff : plain); }
lv_color_t glass_glow(uint32_t accent, uint32_t plain) { return glass_on() ? lv_color_mix(lv_color_white(), lv_color_hex(accent), 56) : lv_color_hex(plain); }

/* ---- cảnh mờ ---- */

/* Trung bình trượt 7 ô theo một chiều; step: khoảng cách giữa hai điểm liền nhau, line: giữa hai dòng */
static void smooth(uint16_t *px, int step, int line)
{
    uint16_t was[SMALL];
    for (int i = 0; i < SMALL; i++)
        for (int c = 0; c < 3; c++) {
            uint16_t *p = px + i * line + c;
            for (int k = 0; k < SMALL; k++) was[k] = p[k * step];
            uint32_t sum = 4 * was[0] + was[1] + was[2] + was[3];
            for (int k = 0; k < SMALL; k++) {
                p[k * step] = (uint16_t)(sum / 7);
                sum += was[LV_MIN(k + 4, SMALL - 1)] - was[LV_MAX(k - 3, 0)];
            }
        }
}

/* light: độ sáng còn lại, tint: phần phủ màu TINT */
static void make_frost(uint16_t *frost, const lv_draw_buf_t *sharp, float light, float tint)
{
    static const float DARK[3] = { TINT & 255, TINT >> 8 & 255, TINT >> 16 };
    for (int y = 0; y < SMALL; y++)
        for (int x = 0; x < SMALL; x++)
            for (int c = 0; c < 3; c++) {
                uint32_t sum = 0;
                for (int k = 0; k < 4; k++) {
                    const uint8_t *s = (const uint8_t *)lv_draw_buf_goto_xy(sharp, (uint32_t)x * 4, (uint32_t)(y * 4 + k)) + c;
                    sum += s[0] + s[4] + s[8] + s[12];
                }
                frost[(y * SMALL + x) * 3 + c] = (uint16_t)(sum * 4);
            }
    for (int i = 0; i < 2; i++) { smooth(frost, 3, SMALL * 3); smooth(frost, SMALL * 3, 3); }
    for (int i = 0; i < SMALL * SMALL; i++) {  /* tối đi, đậm màu hơn rồi phủ một lớp TINT */
        uint16_t *p = frost + i * 3;
        float grey = 0.114f * p[0] + 0.587f * p[1] + 0.299f * p[2];
        for (int c = 0; c < 3; c++) {
            float v = light * (grey + 1.35f * ((float)p[c] - grey));
            p[c] = (uint16_t)(LV_CLAMP(0.0f, v, 255.0f * 64) * (1 - tint) + DARK[c] * 64 * tint);
        }
    }
}

/* Một kênh màu của ảnh mờ, nhân 64. up, down: hai dòng liền nhau; at: ô bên trái; fx, fy: 0..255 */
static inline int soft(const uint16_t *up, const uint16_t *down, int at, int fx, int fy)
{
    int a = up[at] * (256 - fx) + up[at + 3] * fx, b = down[at] * (256 - fx) + down[at + 3] * fx;
    return ((a >> 8) * (256 - fy) + (b >> 8) * fy) >> 8;
}

bool glass_blur(lv_draw_buf_t *to, int y1, int y2, const lv_draw_buf_t *from, int light, int tint)
{
    uint16_t *frost = lv_malloc(SMALL * SMALL * 3 * sizeof(uint16_t));
    if (!frost) return false;
    make_frost(frost, from, (float)light / 100, (float)tint / 100);
    for (int y = y1; y < y2; y++) {
        uint8_t *px = lv_draw_buf_goto_xy(to, 0, (uint32_t)y);
        int v = LV_CLAMP(0, y * 64 + 32 - 128, (SMALL - 1) * 256 - 1);
        const uint16_t *up = frost + (v >> 8) * SMALL * 3, *down = up + SMALL * 3;
        for (int x = 0; x < SIDE; x++, px += 4) {
            int u = LV_CLAMP(0, x * 64 + 32 - 128, (SMALL - 1) * 256 - 1), at = (u >> 8) * 3;
            for (int c = 0; c < 3; c++) px[c] = (uint8_t)((soft(up, down, at + c, u & 255, v & 255) + 32) >> 6);
            px[3] = 255;
        }
    }
    lv_free(frost);
    return true;
}

void glass_reset(glass_page_t p)
{
    page_t *g = &page[p];
    if (!g->pane) return;
    for (uint32_t y = 0; y < g->pane->header.h; y++)
        memcpy(lv_draw_buf_goto_xy(g->pane, 0, y), lv_draw_buf_goto_xy(g->sharp, 0, y + (uint32_t)g->top), SIDE * 4);
    g->rev++;
}

void glass_scene(glass_page_t p, lv_obj_t *img, const lv_draw_buf_t *sharp)
{
    page_t *g = &page[p];
    g->img = img;
    g->sharp = sharp;
    if (!sharp) {
        if (g->pane) lv_draw_buf_destroy(g->pane);
        lv_free(g->frost);
        g->pane = NULL;
        g->frost = NULL;
        return;
    }
    if (!g->pane) g->pane = lv_draw_buf_create(SIDE, p == GLASS_HOME ? HOME_H : SIDE, LV_COLOR_FORMAT_XRGB8888, 0);
    if (!g->frost) g->frost = lv_malloc(SMALL * SMALL * 3 * sizeof(uint16_t));
    if (!g->pane || !g->frost) { glass_scene(p, img, NULL); return; }        /* hết bộ nhớ: bỏ kính */
    make_frost(g->frost, sharp, 0.72f, 0.35f);
    glass_reset(p);
}

/* ---- vẽ một tấm kính vào pane ---- */

static float covered(int x, int y, int h)     /* phần điểm ảnh nằm trong hình, 0..1 */
{
    float sum = 0;
    if (y < 0 || y >= h) return 0;
    for (int k = y * SUB; k < (y + 1) * SUB; k++) sum += LV_CLAMP(0.0f, LV_MIN((float)x + 1, right[k]) - LV_MAX((float)x, left[k]), 1.0f);
    return sum / SUB;
}

static void outline(const spec_t *s, int w, int h, int radius)
{
    for (int k = 0; k < h * SUB; k++) {
        float y = ((float)k + 0.5f) / SUB, r = (float)radius, in = LV_MAX(r - LV_MIN(y, (float)h - y), 0.0f);
        left[k] = r - sqrtf(r * r - in * in);
        right[k] = (float)w - left[k];
        if (s->edge) s->edge(s->arg, (float)w, y, &left[k], &right[k]);
        if (right[k] < left[k]) right[k] = left[k];
    }
}

static void paint(const spec_t *s, page_t *g, int x0, int y0, int w, int h, int radius)
{
    const int tone[3] = { (int)(s->accent & 255), (int)(s->accent >> 8 & 255), (int)(s->accent >> 16 & 255) };
    outline(s, w, h, radius);
    for (int y = 0; y < h; y++) {
        int row = y0 + y;
        if (row < g->top || row >= g->top + (int)g->pane->header.h) continue;
        uint8_t *out = lv_draw_buf_goto_xy(g->pane, 0, (uint32_t)(row - g->top));
        const uint8_t *base = s->edge ? out : lv_draw_buf_goto_xy(g->sharp, 0, (uint32_t)row);      /* hình chữ nhật thì vẽ đè được nhiều lần */
        /* giữa hai mốc này chắc chắn là lòng kính, khỏi tính mép */
        float lo = 0, hi = (float)w;
        for (int k = (y - 2) * SUB; k < (y + 3) * SUB; k++) {
            if (k >= h * SUB && s->edge) break;
            if (k < 0 || k >= h * SUB) { lo = (float)w; break; }
            lo = LV_MAX(lo, left[k]);
            hi = LV_MIN(hi, right[k]);
        }
        int from = (int)ceilf(lo) + 2, to = (int)floorf(hi) - 2;
        bool roof = y < s->roof, eaves = roof && y >= s->roof - 2;
        float part = (float)y / (float)h, rim = roof ? 0.4f : s->edge ? 0.22f : LV_MAX(0.22f, 0.4f - 0.0065f * (float)y);
        int mix = (int)(256 * (s->full ? 0.8f : roof ? 0.55f : s->edge ? 0.15f : 0.2f - 0.12f * part));
        int v = LV_CLAMP(0, row * 64 + 32 - 128, (SMALL - 1) * 256 - 1), fy = v & 255;      /* 1/256 ô của ảnh nhỏ */
        const uint16_t *up = g->frost + (v >> 8) * SMALL * 3, *down = up + SMALL * 3;
        for (int x = LV_MAX(0, -x0); x < w && x0 + x < SIDE; x++) {
            int u = LV_CLAMP(0, (x0 + x) * 64 + 32 - 128, (SMALL - 1) * 256 - 1), fx = u & 255, at = (u >> 8) * 3;
            float in = 1, edge = eaves;
            if (x < from || x >= to) {
                in = covered(x, y, h);
                if (in > 0) {
                    float deep = LV_MIN(LV_MIN(covered(x - 2, y, h), covered(x + 2, y, h)), covered(x, y - 2, h));
                    if (!s->edge) deep = LV_MIN(deep, covered(x, y + 2, h));
                    edge = LV_MAX(edge, 1 - deep);
                }
            }
            uint8_t *px = out + (x0 + x) * 4;
            const uint8_t *was = base + (x0 + x) * 4;
            for (int c = 0; c < 3; c++) {
                int color = soft(up, down, at + c, fx, fy);
                color = (color * (256 - mix) + tone[c] * 64 * mix + (128 << 6)) >> 14;
                if (edge > 0) color += (int)((float)(255 - color) * edge * rim);
                px[c] = (uint8_t)(in >= 1 ? color : was[c] + (int)((float)(color - was[c]) * in));
            }
        }
    }
}

static void draw(lv_event_t *e)
{
    spec_t *s = lv_event_get_user_data(e);
    page_t *g = &page[s->page];
    lv_layer_t *layer = lv_event_get_layer(e);
    lv_obj_t *o = lv_event_get_target_obj(e);
    lv_area_t a, clip, old = layer->_clip_area, from;
    if (!g->pane) return;
    lv_obj_get_coords(o, &a);
    lv_obj_get_coords(g->img, &from);
    if (s->rev != g->rev) {
        paint(s, g, a.x1 - from.x1, a.y1 - from.y1, lv_area_get_width(&a), lv_area_get_height(&a), lv_obj_get_style_radius(o, 0));
        s->rev = g->rev;
    }
    if (!lv_area_intersect(&clip, &a, &old)) return;
    lv_draw_image_dsc_t d;
    lv_draw_image_dsc_init(&d);
    d.src = g->pane;
    from.y1 += g->top;
    from.x2 = from.x1 + SIDE - 1;
    from.y2 = from.y1 + (int)g->pane->header.h - 1;
    layer->_clip_area = clip;
    lv_draw_image(layer, &d, &from);
    layer->_clip_area = old;
}

static void gone(lv_event_t *e) { lv_free(lv_event_get_user_data(e)); }

static void add(lv_obj_t *o, spec_t spec)
{
    spec_t *s = lv_malloc(sizeof(*s));
    *s = spec;
    lv_obj_set_user_data(o, s);
    lv_obj_set_style_bg_opa(o, 0, 0);
    lv_obj_add_event_cb(o, draw, LV_EVENT_DRAW_MAIN, s);
    lv_obj_add_event_cb(o, gone, LV_EVENT_DELETE, s);
}

void glass_tile(lv_obj_t *o, glass_page_t p, uint32_t accent, bool full) { add(o, (spec_t){ .page = p, .accent = accent, .full = full }); }

void glass_shape(lv_obj_t *o, glass_page_t p, uint32_t accent, int roof, glass_edge_t edge, int arg)
{
    add(o, (spec_t){ .page = p, .accent = accent, .roof = roof, .edge = edge, .arg = arg });
}

void glass_change(lv_obj_t *o, uint32_t accent, bool full)
{
    spec_t *s = lv_obj_get_user_data(o);
    if (!s || (s->accent == accent && s->full == full)) return;       /* !s: vừa đổi theme, màn chưa kịp dựng lại */
    s->accent = accent;
    s->full = full;
    s->rev = 0;
    lv_obj_invalidate(o);
}
