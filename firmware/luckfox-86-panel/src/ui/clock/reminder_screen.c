/* Màn lời nhắc: mỗi việc một dải màu tràn viền, màu theo buổi, việc gần nhất cao nhất; chuông mọc dần trong giờ cuối.
 * Chạm một dải để mở các nút, kéo dọc khi có nhiều. Thiết kế: docs/giao-dien.md, docs/giao-dien/loi-nhac.html */
#include "city.h"
#include "lang.h"
#include "land.h"
#include "reminder.h"
#include "scene.h"
#include "screens.h"
#include "voice.h"
#include "widgets.h"
#include <stdio.h>
#include <string.h>

#define HEAD 96                               /* phần đầu màn, đứng yên khi kéo */
#define ROW 112
#define ACTS 112                              /* hàng nút của dải đang mở */
#define BELL 264
#define UNDO_MS 5000
#define MOVE_MS 220
#define CREAM 0xfff3e2
#define DARK 0x1a1530
#define PAD (city_on() ? 14 : 0)              /* ở Thành phố mỗi dải là một ô kính, chữ lùi vào trong */
#define GAP (city_on() ? 14 : 0)

typedef struct { uint32_t bg, deep, ink, sub, bell; } look_t;       /* deep: vòng âm trong cùng; sub: chữ nhỏ */
typedef struct {
    look_t look;
    int h, from, to;                          /* chiều cao đang vẽ, lúc bắt đầu và lúc xong chuyển động */
    char clock[8], day[40], text[REMINDER_TEXT + 4];         /* text đã cắt vừa một dòng */
} band_t;

extern const unsigned char bell_data[];
extern const size_t bell_size;

static lv_obj_t *page, *mic_btn;
static lv_timer_t *timer;
static lv_draw_buf_t *bell;
static band_t band[REMINDERS];
static struct { int px, w, up; char left[72], text[REMINDER_TEXT + 4]; } big;       /* dải đang hiện chữ lớn; up: chuông đã mọc, 0..100 */
static int open_i, scroll, scroll_from, scroll_to;
static int seen_rev, seen_min;
static bool night;
static uint32_t head_ink;
static struct { int y, scroll; bool moved; } finger;

/* ---- màu ---- */

static uint32_t mix(uint32_t a, uint32_t b, int pct)
{
    uint32_t out = 0;
    for (int s = 0; s <= 16; s += 8) out |= ((a >> s & 255) * (uint32_t)(100 - pct) + (b >> s & 255) * (uint32_t)pct + 50) / 100 << s;
    return out;
}

/* Màu của hai cảnh kia, theo buổi như Vịnh biển. Trả về false ở Vịnh biển */
static bool set_look(int i, int hour, uint32_t *last)
{
    if (theme_get() == THEME_BAY) return false;
    int part = hour < 5 || hour >= 22 ? 0 : hour < 10 ? 1 : hour < 15 ? 2 : hour < 19 ? 3 : 4;
    look_t *l = &band[i].look;
    if (city_on()) {
        static const uint32_t GLOW[] = { 0xa78bff, 0xffe9a8, 0x8fd3ff, 0xffc15a, 0xff6b8b };
        *l = (look_t){ GLOW[part], GLOW[part], 0xffffff, 0xd5dae4, 0xffffff };
        if (reminder[i].gone) l->bg = 0x8a8f9c;
        return true;
    }
    const land_t *c = land();
    bool dem = !c->light;                     /* cảnh đêm: mọi bậc đều tối */
    const look_t PART[] = {
        { 0x204935, 0x112b21, 0xdcefe6, 0, 0 }, dem ? (look_t){ 0x2a4a35, 0x3c6243, c->ink, 0, 0 } : (look_t){ 0xe3efb0, c->ripe, LAND_DARK, 0, 0 },
        { c->water, scene_mix(c->water, c->sky[1], 30), land_wet(c), 0, 0 }, { c->tier[1], c->tier[dem ? 5 : 3], land_ink(c, 1), 0, 0 },
        dem ? (look_t){ 0x5a4a22, 0x3b3016, c->ink, 0, 0 } : (look_t){ 0x9a4035, 0x743629, CREAM, 0, 0 },
    };
    *l = PART[part];
    bool same = l->bg == *last;
    *last = same ? 0 : l->bg;
    if (same) l->bg = scene_mix(l->bg, l->deep, 28);
    if (reminder[i].gone) *l = (look_t){ 0x4a524c, 0, CREAM, 0, 0 };
    l->sub = scene_mix(l->ink, l->bg, 22);
    l->bell = l->ink;
    return true;
}

static void set_looks(void)
{
    static const struct { int until; uint32_t bg, deep, ink; } PART[] = {
        { 5, 0x30286b, 0x4a3f96, CREAM }, { 10, 0xffe9a8, 0xffcf62, DARK }, { 15, 0x8fd3ff, 0x5fb2ea, DARK },
        { 19, 0xffc15a, 0xee8c3c, DARK }, { 22, 0xb73d63, 0x8d2b57, CREAM }, { 24, 0x30286b, 0x4a3f96, CREAM },
    };
    uint32_t last = 0;
    for (int i = 0; i < reminder_count; i++) {
        struct tm tm;
        int p = 0;
        localtime_r(&reminder[i].at, &tm);
        if (set_look(i, tm.tm_hour, &last)) continue;
        while (tm.tm_hour >= PART[p].until) p++;
        uint32_t bg = PART[p].bg, deep = PART[p].deep, text = PART[p].ink;
        bool same = bg == last;               /* hai dải liền nhau cùng buổi: dải sau đậm hơn một nấc */
        last = same ? 0 : bg;
        if (same) bg = mix(bg, deep, 28);
        look_t *l = &band[i].look;
        *l = (look_t){ bg, deep, text, mix(text, bg, 25), text };
        if (night) {
            uint32_t c = text == DARK ? bg : 0xa99cf0, dim = mix(c, 0, 32);
            *l = (look_t){ mix(bg, 0, i ? 88 : 100), mix(deep, 0, 78), c, dim, dim };
        }
        if (reminder[i].gone) *l = (look_t){ night ? 0x121212 : 0x4a4558, 0, CREAM, 0xc9c2d3, 0 };
    }
}

/* ---- bố cục ---- */

static int big_band(void) { return open_i > 0 ? open_i : 0; }

static int target(int i)
{
    int n = reminder_count, row = n > 4 ? 104 : n == 4 ? 116 : 140;
    if (open_i == 0) return i ? ROW : n == 1 ? 720 : 496;
    if (open_i > 0) return i == 0 ? HEAD + 100 : i == open_i ? 300 : ROW;
    return i ? row : n > 4 ? 372 : 720 - (n - 1) * row;
}

static int total(void)
{
    int sum = 0;
    for (int i = 0; i < reminder_count; i++) sum += band[i].h;
    return sum;
}

static int width(const char *t, int px) { return lv_text_get_width(t, lv_strlen(t), fonts_make(px), 0); }

/* Bỏ bớt chữ ở cuối rồi thêm dấu ba chấm, tới khi vừa */
static void shorten(char *t, bool (*fits)(const char *, int), int arg)
{
    size_t n = strlen(t);
    while (n && !fits(t, arg)) {
        do n--; while (n && ((unsigned char)t[n] & 0xC0) == 0x80);
        while (n && t[n - 1] == ' ') n--;
        strcpy(t + n, "...");
    }
}

static bool fits_row(const char *t, int w) { return width(t, 34) <= w; }

static int big_height(const char *t)
{
    lv_point_t p;
    lv_font_t *f = fonts_make(big.px);
    int gap = big.px * 102 / 100 - f->line_height;            /* âm: dòng của font cao hơn bước dòng muốn có */
    lv_text_get_size(&p, t, f, -big.px * 3 / 100, gap, big.w, LV_TEXT_FLAG_NONE);
    return p.y + gap;
}

static bool fits_big(const char *t, int h) { return big_height(t) <= h; }

static void set_big(time_t now)
{
    static const int SIZE[] = { 150, 112, 96, 72, 56, 40 };
    int i = big_band(), k = reminder_count == 1 ? 0 : 1;
    const char *t = reminder[i].text;
    bool wordy = strlen(t) > 32;
    big.up = LV_CLAMP(0, 100 - (int)(reminder[i].at / 60 - now / 60) * 100 / 60, 100);
    big.w = wordy ? 620 - 190 * LV_MAX(big.up, 35) / 100 : big.up > 30 ? 420 : 460;
    int room = target(i) - (i == open_i ? ACTS : 0) - (i ? 14 : HEAD) - 70;
    for (;; k++) {
        big.px = SIZE[k];
        if (fits_big(t, room) || big.px == 40) break;
    }
    strcpy(big.text, t);
    shorten(big.text, fits_big, room);
    reminder_left(reminder[i].at, now, big.left, sizeof(big.left));
    if (reminder[i].days) {
        char every[32];
        reminder_repeat(reminder[i].days, every, sizeof(every));
        snprintf(big.left + strlen(big.left), sizeof(big.left) - strlen(big.left), "%s%s", big.left[0] ? ", " : "", every);
    }
}

/* Tính lại mọi thứ phụ thuộc danh sách, giờ hiện tại và dải đang mở */
static void layout(void)
{
    time_t now = time(NULL);
    struct tm tm;
    localtime_r(&now, &tm);
    night = tm.tm_year + 1900 >= 2024 && reminder_night(tm.tm_hour);
    seen_min = (int)(now / 60);
    seen_rev = reminder_rev;
    set_looks();
    for (int i = 0; i < reminder_count; i++) {
        band_t *b = &band[i];
        reminder_clock(reminder[i].at, b->clock, sizeof(b->clock));
        reminder_day(reminder[i].at, now, b->day, sizeof(b->day));
        if (reminder[i].days && i != big_band()) reminder_repeat(reminder[i].days, b->day, sizeof(b->day));      /* dải nhỏ chỉ đủ chỗ cho một thứ */
        strcpy(b->text, reminder[i].text);
        shorten(b->text, fits_row, reminder[i].gone ? 310 - 2 * PAD : 502 - 2 * PAD - (b->day[0] ? width(b->day, 26) + 20 : 0));
        b->to = target(i);
    }
    if (reminder_count) set_big(now);
}

/* ---- vẽ ---- */

static void rect(lv_layer_t *l, int x, int y, int w, int h, int radius, uint32_t color)
{
    lv_draw_rect_dsc_t d;
    lv_draw_rect_dsc_init(&d);
    d.bg_color = lv_color_hex(color);
    d.radius = radius;
    lv_area_t a = { x, y, x + w - 1, y + h - 1 };
    if (w > 0 && h > 0) lv_draw_rect(l, &d, &a);
}

static void disc(lv_layer_t *l, int x, int y, int r, uint32_t color) { rect(l, x - r, y - r, 2 * r, 2 * r, LV_RADIUS_CIRCLE, color); }

static void word(lv_layer_t *l, const char *t, int x, int baseline, int px, uint32_t color)
{
    lv_font_t *f = fonts_make(px);
    int y = baseline - (f->line_height - f->base_line);
    lv_draw_label_dsc_t d;
    lv_draw_label_dsc_init(&d);
    d.font = f;
    d.color = lv_color_hex(color);
    d.text = t;
    d.text_local = 1;
    if (px > 60) d.letter_space = -px * 3 / 100;
    lv_area_t a = { x, y, x + 719, y + f->line_height - 1 };
    lv_draw_label(l, &d, &a);
}

static void button(lv_layer_t *l, int x, int y, int w, int h, uint32_t bg, uint32_t color, const char *t)
{
    if (city_on()) city_pane(l, x, y, w, h, 28, bg, color == DARK);
    else rect(l, x, y, w, h, 28, bg);
    word(l, t, x + (w - width(t, 30)) / 2, y + h / 2 + 11, 30, color);
}

/* x, y: tâm chuông; angle: độ */
static void draw_bell(lv_layer_t *l, int x, int y, int size, int angle, uint32_t color)
{
    if (!bell) return;
    lv_draw_image_dsc_t d;
    lv_draw_image_dsc_init(&d);
    d.src = bell;
    d.recolor = lv_color_hex(color);
    d.recolor_opa = LV_OPA_COVER;
    d.scale_x = d.scale_y = size * 256 / BELL;
    d.rotation = angle * 10;
    d.pivot = (lv_point_t){ BELL / 2, BELL / 2 };
    lv_area_t a = { x - BELL / 2, y - BELL / 2, x + BELL / 2 - 1, y + BELL / 2 - 1 };
    lv_draw_image(l, &d, &a);
}

static void ring(lv_layer_t *l, int x, int y, int r, uint32_t color, int opa)
{
    lv_draw_rect_dsc_t d;
    lv_draw_rect_dsc_init(&d);
    d.bg_opa = 0;
    d.border_color = lv_color_hex(color);
    d.border_opa = (lv_opa_t)(opa * 255 / 100);
    d.border_width = 3;
    d.radius = LV_RADIUS_CIRCLE;
    lv_area_t a = { x - r, y - r, x + r - 1, y + r - 1 };
    lv_draw_rect(l, &d, &a);
}

/* Ô kính của dải i; chỗ nằm sau phần đầu màn và hàng nút thì để trống */
static void draw_card(lv_layer_t *l, int i, int y)
{
    int top = i ? y : y + HEAD, end = y + band[i].h - (i == open_i ? ACTS : GAP);
    city_pane(l, 24, top, 672, end - top, 28, band[i].look.bg, false);
}

static void draw_big(lv_layer_t *l, int i, int y)
{
    const band_t *b = &band[i];
    const look_t *c = &b->look;
    int ground = y + b->h - (i == open_i ? ACTS : GAP), size = i ? 190 : BELL, x = i ? 600 : 560;
    int bell_y = ground + size * (18 - big.up * 60 / 100) / 100, from = i ? 1 : 0;
    static const int R[3] = { 330, 235, 150 };
    lv_area_t old = l->_clip_area;
    l->_clip_area.y2 = LV_MIN(old.y2, ground - 1 - PAD / 7);
    if (city_on()) { l->_clip_area.x1 = LV_MAX(old.x1, 26); l->_clip_area.x2 = LV_MIN(old.x2, 693); l->_clip_area.y1 = LV_MAX(old.y1, y + (i ? 2 : HEAD + 2)); }
    if (l->_clip_area.y1 <= l->_clip_area.y2) {
        for (int k = from; k < 3; k++)
            if (city_on()) ring(l, x, bell_y, R[k] * 60 / 100, c->bg, 30 + k * 25);
            else disc(l, x, bell_y, R[k] + (reminder_count == 1 ? 70 : 0), mix(c->bg, c->deep, 85 * (k - from + 1) / (3 - from)));
        draw_bell(l, x, bell_y, size, -14 * big.up / 100, c->bell);
        char at[32];
        int top = y + (i ? 14 : HEAD);
        snprintf(at, sizeof(at), b->day[0] ? "%s, %s" : "%s%s", b->day, b->clock);
        word(l, at, 36 + PAD, top + 44, 42, c->ink);
        word(l, big.left, 36 + PAD + width(at, 42) + 18, top + 44, 28, c->sub);
        lv_font_t *f = fonts_make(big.px);
        lv_draw_label_dsc_t d;
        lv_draw_label_dsc_init(&d);
        d.font = f;
        d.color = lv_color_hex(c->ink);
        d.text = big.text;
        d.letter_space = -big.px * 3 / 100;
        d.line_space = big.px * 102 / 100 - f->line_height;
        int line = top + 64 + big.px * 90 / 100 - (f->line_height - f->base_line);
        int left = (big.px > 80 ? 32 : 35) + PAD;
        lv_area_t a = { left, line, left + big.w - 1, line + 719 };
        lv_draw_label(l, &d, &a);
    }
    l->_clip_area = old;
    if (i != open_i) return;
    if (!city_on()) rect(l, 0, ground, 720, ACTS, 0, mix(c->bg, c->deep, 55));
    uint32_t face = city_on() ? DARK : land_on() ? c->bg : night ? 0x000000 : c->ink == DARK ? c->bg : DARK;
    if (reminder[i].days) {
        button(l, 24, ground + 12, 214, 88, c->ink, face, tr("Lùi 15 phút"));
        button(l, 253, ground + 12, 214, 88, c->bg, c->ink, tr("Bỏ lần này"));
        button(l, 482, ground + 12, 214, 88, c->bg, c->ink, tr("Bỏ hẳn"));
        return;
    }
    button(l, 24, ground + 12, 328, 88, c->ink, face, tr("Lùi 15 phút"));
    button(l, 368, ground + 12, 328, 88, c->bg, c->ink, tr("Bỏ nhắc"));
}

static void draw_row(lv_layer_t *l, int i, int y)
{
    const band_t *b = &band[i];
    int mid = i ? y + b->h / 2 : y + HEAD + (b->h - HEAD) / 2 - (reminder[i].gone ? 0 : 8);
    mid -= GAP / 2;
    if (reminder[i].gone) {
        word(l, tr("Đã bỏ"), 34 + PAD, mid + 10, 28, b->look.sub);
        word(l, b->text, 150 + PAD, mid + 12, 34, b->look.ink);
        button(l, 486 - PAD, mid - 36, 210, 72, CREAM, DARK, tr("Hoàn tác"));
        return;
    }
    word(l, b->clock, 34 + PAD, mid + 15, 42, b->look.ink);
    word(l, b->text, 184 + PAD, mid + 13, 34, b->look.ink);
    word(l, b->day, 686 - PAD - width(b->day, 26), mid + 12, 26, b->look.sub);
}

static uint32_t empty_ink(void) { return city_on() ? 0xffffff : land_on() ? land_ink(land(), 1) : night ? 0xffc15a : DARK; }

static void draw_empty(lv_layer_t *l)
{
    static const uint32_t DAY[3] = { 0xfab24e, 0xf5a043, 0xee8c3c }, NIGHT[3] = { 0x0d0805, 0x180f08, 0x26170b };
    const land_t *c = land();
    uint32_t text = empty_ink(), sub = theme_get() != THEME_BAY ? text : night ? 0xa8682c : 0x4a3530;
    if (theme_get() == THEME_BAY) rect(l, 0, 0, 720, 720, 0, night ? 0x000000 : 0xffc15a);
    if (land_on()) rect(l, 0, 0, 720, 720, 0, c->tier[1]);
    for (int k = 0; k < 3; k++) {
        int r = (int[]){ 430, 310, 200 }[k];
        if (city_on()) ring(l, 540, 700, r, 0xffc15a, 30 + k * 25);
        else disc(l, 540, 700, r, land_on() ? c->tier[k + 2] : (night ? NIGHT : DAY)[k]);
    }
    draw_bell(l, 540, 700, BELL, 0, city_on() ? 0xffc15a : land_on() ? text : night ? 0xa8682c : DARK);
    word(l, tr("Chưa có"), 34, 196, 96, text);
    word(l, tr("gì phải nhớ"), 34, 292, 96, text);
    word(l, voice_wake_enabled() ? tr("Nói “Alexa” rồi bảo") : tr("Chạm micro rồi nói"), 38, 360, 30, sub);
    word(l, tr("“7 giờ sáng mai"), 38, 408, 36, text);
    word(l, tr("nhắc mình mang ô”"), 38, 452, 36, text);
}

/* Dải nằm sau phần đầu màn */
static int head_band(void)
{
    int y = -scroll, i = 0;
    while (i < reminder_count - 1 && y + band[i].h <= HEAD / 2) y += band[i++].h;
    return i;
}

static void draw(lv_event_t *e)
{
    lv_layer_t *l = lv_event_get_layer(e);
    int y = -scroll, live = 0;
    lv_area_t old = l->_clip_area;
    if (!reminder_count) draw_empty(l);
    for (int i = 0; i < reminder_count; i++) {
        int h = band[i].h;
        live += !reminder[i].gone;
        l->_clip_area.y1 = LV_MAX(old.y1, y);
        l->_clip_area.y2 = LV_MIN(old.y2, y + h - 1);
        if (l->_clip_area.y1 <= l->_clip_area.y2) {
            if (city_on()) draw_card(l, i, y);
            else rect(l, 0, y, 720, h, 0, band[i].look.bg);
            if (i == big_band() && !reminder[i].gone) draw_big(l, i, y);
            else draw_row(l, i, y);
        }
        y += h;
    }
    l->_clip_area = old;
    if (land_on() && reminder_count) {
        if (y < 720) rect(l, 0, y, 720, 720 - y, 0, land()->tier[7]);
        y = -scroll;
        for (int i = 1; i < reminder_count; i++) {
            y += band[i - 1].h;
            if (y > -LAND_EDGE && y < 720 + LAND_EDGE) land_edge(l, 0, y, i, band[i].look.bg, land()->bank);
        }
    } else if (reminder_count && y < 720 && !city_on()) rect(l, 0, y, 720, 720 - y, 0, night ? 0x000000 : DARK);
    if (scroll > 0 && city_on()) {            /* che các ô vừa cuộn lên */
        l->_clip_area.y2 = LV_MIN(old.y2, HEAD - 5);
        if (l->_clip_area.y1 <= l->_clip_area.y2) city_draw(l);
        l->_clip_area = old;
    } else if (scroll > 0) rect(l, 0, 0, 720, HEAD, 0, band[head_band()].look.bg);
    word(l, tr("Lời nhắc"), 92, 61, 30, head_ink);
    if (live > 1) {
        char n[16];
        snprintf(n, sizeof(n), tr_n("%d việc", live), live);
        word(l, n, 92 + width(tr("Lời nhắc"), 30) + 16, 61, 24, band[head_band()].look.sub);
    }
}

/* Vẽ lại; hai nút ở đầu màn lấy màu chữ của dải nằm sau chúng */
static void redraw(void)
{
    uint32_t c = reminder_count ? band[head_band()].look.ink : empty_ink();
    if (c != head_ink) { head_ink = c; lv_obj_set_style_text_color(page, lv_color_hex(c), 0); }
    lv_obj_invalidate(page);
}

/* ---- chuyển động ---- */

static void step(void *var, int32_t v)
{
    (void)var;
    for (int i = 0; i < reminder_count; i++) band[i].h = band[i].from + (band[i].to - band[i].from) * v / 256;
    scroll = scroll_from + (scroll_to - scroll_from) * v / 256;
    redraw();
}

/* Đưa các dải từ chỗ đang đứng tới bố cục mới; dải đang mở phải nằm trọn trong màn */
static void move(void)
{
    layout();
    int sum = 0, y = 0;
    for (int i = 0; i < reminder_count; i++) {
        band[i].from = band[i].h;
        if (i < open_i) y += band[i].to;
        sum += band[i].to;
    }
    scroll_from = scroll;
    scroll_to = scroll;
    if (open_i == 0) scroll_to = 0;
    if (open_i > 0) scroll_to = LV_CLAMP(y + band[open_i].to - 720, scroll_to, y - HEAD);
    scroll_to = LV_CLAMP(0, scroll_to, LV_MAX(sum - 720, 0));
    lv_anim_t a;
    lv_anim_init(&a);
    lv_anim_set_var(&a, page);
    lv_anim_set_exec_cb(&a, step);
    lv_anim_set_values(&a, 0, 256);
    lv_anim_set_duration(&a, MOVE_MS);
    lv_anim_set_path_cb(&a, lv_anim_path_ease_out);
    lv_anim_start(&a);
}

/* Danh sách đổi thì vẽ thẳng bố cục mới */
static void settle(void)
{
    lv_anim_delete(page, step);
    layout();
    for (int i = 0; i < reminder_count; i++) band[i].h = band[i].to;
    scroll = LV_CLAMP(0, scroll, LV_MAX(total() - 720, 0));
    redraw();
}

/* ---- thao tác ---- */

static void back(lv_event_t *e) { (void)e; screen_open(&screen_home); }

static void tap(int x, int y)
{
    int top = -scroll, i = 0;
    while (i < reminder_count && y >= top + band[i].h) top += band[i++].h;
    if (i == reminder_count) return;
    if (reminder[i].gone) {
        if (x < 470) return;
        reminder_hide(i, 0);
        move();
    } else if (i == open_i && y >= top + band[i].h - ACTS) {
        bool repeats = reminder[i].days;
        if (x < (repeats ? 245 : 360)) {
            open_i = reminder_postpone(i, 15 * 60);
            settle();
        } else if (repeats && x < 474) {
            open_i = reminder_skip(i);
            settle();
        } else {
            reminder_hide(i, lv_tick_get() | 1);
            open_i = -1;
            move();
        }
    } else {
        open_i = i == open_i ? -1 : i;
        move();
    }
}

static void touch(lv_event_t *e)
{
    lv_point_t p;
    lv_event_code_t code = lv_event_get_code(e);
    if (code != LV_EVENT_PRESSED && code != LV_EVENT_PRESSING && code != LV_EVENT_CLICKED) return;
    lv_indev_get_point(lv_indev_active(), &p);
    if (code == LV_EVENT_PRESSED) { finger.y = p.y; finger.moved = false; }
    if (code == LV_EVENT_CLICKED && !finger.moved) tap(p.x, p.y);
    if (code != LV_EVENT_PRESSING) return;
    if (!finger.moved) {
        if (LV_ABS(p.y - finger.y) <= 12 || lv_anim_get(page, step)) return;
        finger.moved = true;
        finger.scroll = scroll;
    }
    int to = LV_CLAMP(0, finger.scroll + finger.y - p.y, LV_MAX(total() - 720, 0));
    if (to != scroll) { scroll = to; redraw(); }
}

static void drop_gone(bool all)
{
    for (int i = reminder_count - 1; i >= 0; i--) {
        if (!reminder[i].gone || (!all && lv_tick_elaps(reminder[i].gone) < UNDO_MS)) continue;
        reminder_remove(i);
        memmove(&band[i], &band[i + 1], sizeof(band[0]) * (size_t)(reminder_count - i));
        if (open_i == i) open_i = -1;
        else if (open_i > i) open_i--;
        seen_rev = reminder_rev;
        if (!all) move();
    }
}

static void tick(lv_timer_t *t)
{
    (void)t;
    drop_gone(false);
    if (seen_rev != reminder_rev) { open_i = -1; settle(); }       /* vừa reo, hoặc vừa thêm bằng giọng nói */
    else if (seen_min != (int)(time(NULL) / 60) && !lv_anim_get(page, step)) settle();
    bool shown = !lv_obj_has_flag(mic_btn, LV_OBJ_FLAG_HIDDEN);
    if (wake_mic_update(mic_btn) != shown) redraw();         /* màn trống đổi câu hướng dẫn theo */
}

static void create(lv_obj_t *root)
{
    bell = scene_decode(bell_data, bell_size, true);
    open_i = -1;
    scroll = 0;
    head_ink = 0;
    if (city_on()) city_back(root, (city_t){ .side = true });
    page = box(root, 720, 720, lv_color_black());
    lv_obj_set_style_radius(page, 0, 0);
    lv_obj_set_style_bg_opa(page, 0, 0);
    lv_obj_add_event_cb(page, draw, LV_EVENT_DRAW_MAIN, NULL);
    lv_obj_t *hit = box(page, 720, 720 - HEAD, lv_color_black());
    lv_obj_set_style_bg_opa(hit, 0, 0);
    lv_obj_set_y(hit, HEAD);
    lv_obj_add_event_cb(hit, touch, LV_EVENT_ALL, NULL);
    header_btn(page, 8, 8, "chevron-left", back);
    mic_btn = wake_mic(page, 624);
    lv_obj_set_y(mic_btn, 8);
    settle();
    timer = lv_timer_create(tick, 100, NULL);
}

static void destroy(void)
{
    lv_timer_delete(timer);
    drop_gone(true);
    if (bell) lv_draw_buf_destroy(bell);
}

const screen_t screen_reminder = { .create = create, .destroy = destroy, .ring = { 0xd9943a, 0xffc15a } };
