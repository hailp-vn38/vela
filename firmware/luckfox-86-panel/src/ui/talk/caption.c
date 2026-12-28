#include "caption.h"
#include "fonts.h"
#include "protocol.h"
#include "src/misc/lv_text_private.h"
#include <string.h>

#define W CAPTION_W
#define H CAPTION_H_PX
#define BASELINE 38                           /* đủ cho dấu của chữ hoa ở mức chữ lớn nhất */
#define STRIP 1024                            /* băng chữ vòng tròn, lũy thừa của 2, rộng hơn khung cộng phần vẽ trước */
#define AHEAD 96                              /* vẽ sẵn chừng này px trước mép hiện chữ */
#define GLYPH_MAX 64
#define PACE 0.13f                            /* px/ms khi chưa đủ chữ để đo */
#define EDGE ((float)W)                       /* chữ mới hiện tới đây thì dòng bắt đầu trôi */
#define KNEE 120.0f                           /* đoạn chuyển êm từ đứng yên sang trôi */
#define SOFT 48.0f                            /* bề rộng mép mờ */
#define HOLD_MS 1500                          /* hiện hết chữ thì để lại chừng này cho kịp đọc, rồi mờ dần */
#define FADE_MS 400

static lv_obj_t *view;
static lv_image_dsc_t dsc;
static uint8_t px[W * H], strip[H][STRIP];    /* A8 */
static char text[TEXT_MAX];
static uint32_t next, last;                   /* ký tự kế tiếp chưa vẽ vào băng; lần chạy trước */
static int pen, cleared, words;               /* px, tính từ đầu câu trả lời */
static float front, speed;                    /* mép hiện chữ (px) và tốc độ của nó (px/ms) */
static float rest;                            /* đã hiện hết và chờ được bao lâu, ms */

static float unit(float v) { return v < 0 ? 0 : v > 1 ? 1 : v; }

/* Vẽ một ký tự vào băng. Mỗi ký tự chỉ vẽ một lần, sau đó mỗi khung chỉ còn chép điểm ảnh */
static void load_glyph(void)
{
    static uint8_t mem[GLYPH_MAX * GLYPH_MAX + LV_DRAW_BUF_ALIGN];
    lv_draw_buf_t tmp;
    lv_font_glyph_dsc_t g;
    uint32_t cp = lv_text_encoded_next(text, &next), peek = next;
    if (cp == ' ') words++;
    for (; cleared < pen + GLYPH_MAX * 2; cleared++)
        for (int y = 0; y < H; y++) strip[y][cleared & (STRIP - 1)] = 0;
    if (!lv_font_get_glyph_dsc(FONT_TITLE, &g, cp, lv_text_encoded_next(text, &peek))) return;
    int x = pen + g.ofs_x, top = BASELINE - g.box_h - g.ofs_y;
    pen += g.adv_w;
    if (!g.box_w || !g.box_h || g.box_w > GLYPH_MAX || g.box_h > GLYPH_MAX) return;
    lv_draw_buf_init(&tmp, g.box_w, g.box_h, LV_COLOR_FORMAT_A8, LV_STRIDE_AUTO, lv_draw_buf_align(mem, LV_COLOR_FORMAT_A8), GLYPH_MAX * GLYPH_MAX);
    const lv_draw_buf_t *b = lv_font_get_glyph_bitmap(&g, &tmp);
    if (!b) return;
    for (int r = LV_MAX(0, -top); r < g.box_h && top + r < H; r++)
        for (int c = LV_MAX(0, -x); c < g.box_w; c++) {
            uint8_t *d = &strip[top + r][(x + c) & (STRIP - 1)], s = b->data[(uint32_t)r * b->header.stride + (uint32_t)c];
            if (s > *d) *d = s;
        }
    lv_font_glyph_release_draw_data(&g);
}

/* Dòng đứng yên tới khi mép hiện chữ gần EDGE, rồi tăng tốc êm tới đúng tốc độ của mép */
static float scrolled(void)
{
    float u = front - EDGE;
    return u <= -KNEE ? 0 : u >= KNEE ? u : (u + KNEE) * (u + KNEE) / (4 * KNEE);
}

/* Chép phần băng đang ở trong khung, nội suy nửa điểm ảnh để trôi không bị nấc, làm mờ hai mép */
static void render(void)
{
    static uint16_t fade[W];
    float at = scrolled();
    int from = (int)at, frac = (int)((at - (float)from) * 256);
    for (int x = 0; x < W; x++) {
        float right = unit((front - at - (float)x) / SOFT), left = at > 0 ? unit(1 - unit(at / SOFT) * (1 - (float)x / SOFT)) : 1;
        fade[x] = (uint16_t)(256 * right * left);
    }
    for (int y = 0; y < H; y++)
        for (int x = 0; x < W; x++) {
            int a = strip[y][(from + x) & (STRIP - 1)], b = strip[y][(from + x + 1) & (STRIP - 1)];
            px[y * W + x] = (uint8_t)((a * (256 - frac) + b * frac) * fade[x] >> 16);
        }
    lv_obj_invalidate(view);
}

void caption_clear(void)
{
    text[0] = 0;
    next = 0;
    pen = cleared = words = 0;
    front = speed = rest = 0;
    lv_obj_set_style_image_opa(view, LV_OPA_COVER, 0);
    render();
}

void caption_set(const char *t) { lv_strlcpy(text, t, sizeof(text)); }

static void hide_when_read(float dt)
{
    rest += dt;
    if (rest >= HOLD_MS + FADE_MS) caption_clear();
    else if (rest > HOLD_MS) lv_obj_set_style_image_opa(view, (lv_opa_t)(255 * (1 - (rest - HOLD_MS) / FADE_MS)), 0);
}

void caption_step(bool waiting)
{
    float dt = (float)LV_MIN(lv_tick_elaps(last), 50);
    last = lv_tick_get();
    for (int i = 0; i < 3 && text[next] && (float)pen < front + AHEAD; i++) load_glyph();   /* chia đều việc vẽ chữ ra các khung */
    float left = (float)pen + SOFT - front;   /* thêm SOFT để chữ cuối hiện rõ hẳn */
    if (text[next]) left -= SOFT;
    if (left < 0.5f || !text[0]) {
        speed = 0;
        if (waiting && text[0]) hide_when_read(dt);
        return;
    }
    float want = words < 4 ? PACE : (float)pen / (float)(words * CAPTION_WORD_MS);
    want = LV_MIN(want, left / 150);          /* sắp hết chữ thì chậm dần, có câu mới thì nhanh dần */
    speed += (want - speed) * LV_MIN(1, dt / 120);
    front += LV_MIN(speed * dt, left);
    render();
}

lv_obj_t *caption_create(lv_obj_t *parent, int x, int y, lv_color_t color)
{
    dsc = (lv_image_dsc_t){ .header = { .magic = LV_IMAGE_HEADER_MAGIC, .cf = LV_COLOR_FORMAT_A8, .w = W, .h = H, .stride = W },
                            .data_size = sizeof(px), .data = px };
    view = lv_image_create(parent);
    lv_image_set_src(view, &dsc);
    lv_obj_set_pos(view, x, y);
    lv_obj_set_style_image_recolor(view, color, 0);
    lv_obj_set_style_image_recolor_opa(view, LV_OPA_COVER, 0);
    return view;
}
