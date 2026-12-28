/* Màn hẹn giờ: mặt nước là thời gian còn lại, kéo lên xuống để đặt hoặc thêm bớt; con thuyền nổi trên đó.
 * Có từ hai hẹn giờ thì mỗi cái một cột nước. Thiết kế: docs/giao-dien.md, docs/giao-dien/hen-gio.html */
#include "city.h"
#include "countdown.h"
#include "lang.h"
#include "land.h"
#include "scene.h"
#include "screens.h"
#include "stage.h"
#include "widgets.h"
#include <stdio.h>
#include <string.h>
#include <time.h>

#define FLOOR 584                             /* mực nước 0 phút */
#define BED (FLOOR + 4)                       /* đáy biển, chỗ đặt nút */
#define STEP 66                               /* khoảng cách hai vạch */
#define MARKS 8
#define BOAT_X 540
#define BOAT 132
#define WAVE WAVE_H                           /* dải sóng nằm giữa mặt nước */

enum { SETTING = -2, ALL = -1 };              /* view; từ 0: đang xem hẹn giờ đó */

typedef struct { uint32_t sky[3], water[3], bed, up, in, key; } look_t;       /* up, in: chữ trên trời, chữ dưới nước; key: chữ trên nút chính */
static const look_t LOOK[COUNTDOWNS] = {
    { { 0x12352e, 0x18443b, 0x205549 }, { 0x7fe0b8, 0x6bcba5, 0x59b592 }, 0x0b2620, 0x7fe0b8, 0x0f3029, 0x0f3029 },
    { { 0x132f4a, 0x193c5d, 0x214b72 }, { 0x8fd3ff, 0x7abfeb, 0x66a9d5 }, 0x0c2135, 0x8fd3ff, 0x102b44, 0x102b44 },
    { { 0x29214d, 0x342a61, 0x413577 }, { 0xb7a0ff, 0xa28be9, 0x8d77d0 }, 0x1c1638, 0xb7a0ff, 0x221a45, 0x221a45 },
};
static const look_t HELD = { { 0x26302e, 0x2d3936, 0x36433f }, { 0xa3b5af, 0x93a59f, 0x84958f }, 0x1a2220, 0xc3d1cc, 0x202a28, 0x202a28 };

static const int MARK[MARKS] = { 0, 5, 10, 15, 30, 60, 120, 180 };       /* phút; các vạch cách đều nhau */

extern const unsigned char timer_boat_data[];
extern const size_t timer_boat_size;

static lv_obj_t *root_obj, *page, *sub_lbl, *mic_btn;
static lv_timer_t *timer;
static lv_draw_buf_t *boat;
static int view, want = 10;                   /* want: số phút đang đặt */
static int built;                             /* đang có và đang dừng những cái nào, lúc dựng màn */
static bool stale;
static int shown_s[COUNTDOWNS], shown_y[COUNTDOWNS];
static struct { int from, offset; bool moved; } finger;

/* ---- thước ---- */

static int level(int s)
{
    int m = 1;
    while (m < MARKS - 1 && s > MARK[m] * 60) m++;
    int low = MARK[m - 1] * 60, span = MARK[m] * 60 - low;
    return LV_MAX(FLOOR - STEP * (m - 1) - (s - low) * STEP / span, FLOOR - STEP * (MARKS - 1));
}

static int minutes_at(int y)
{
    int up = LV_CLAMP(0, FLOOR - y, STEP * (MARKS - 1) - 1), m = up / STEP;
    float min = (float)MARK[m] + (float)(up % STEP) * (float)(MARK[m + 1] - MARK[m]) / STEP;
    int round = min < 15 ? 1 : min < 60 ? 5 : 15;
    return LV_CLAMP(1, (int)(min / (float)round + 0.5f) * round, COUNTDOWN_MAX / 60);
}

/* ---- vẽ ---- */

static void rect(lv_layer_t *l, int x1, int y1, int x2, int y2, int radius, uint32_t color)
{
    if (x1 > x2 || y1 > y2) return;
    lv_draw_rect_dsc_t d;
    lv_draw_rect_dsc_init(&d);
    d.bg_color = lv_color_hex(color);
    d.radius = radius;
    lv_area_t a = { x1, y1, x2, y2 };
    lv_draw_rect(l, &d, &a);
}

static void word(lv_layer_t *l, const char *t, int x, int baseline, int px, int space, uint32_t color)
{
    lv_font_t *f = px == 24 ? FONT_BODY : fonts_make(px);
    int y = baseline - (f->line_height - f->base_line);
    lv_draw_label_dsc_t d;
    lv_draw_label_dsc_init(&d);
    d.font = f;
    d.color = lv_color_hex(color);
    d.text = t;
    d.text_local = 1;
    d.letter_space = space;
    lv_area_t a = { x, y, x + 719, y + f->line_height - 1 };
    lv_draw_label(l, &d, &a);
}

/* Hai dòng số; dưới một phút chỉ còn số giây */
static void face(int s, char a[8], char b[8])
{
    b[0] = 0;
    if (s < 60) { snprintf(a, 8, "%d", s); return; }
    if (s < 3600) snprintf(a, 8, "%02d", s / 60);
    else snprintf(a, 8, "%d:%02d", s / 3600, s / 60 % 60);
    snprintf(b, 8, "%02d", s % 60);
}

static void big(lv_layer_t *l, const char *t, int x, int baseline, int px, uint32_t color) { word(l, t, x, baseline, px, -px * 45 / 1000, color); }

static void draw_marks(lv_layer_t *l, uint32_t color)
{
    for (int m = 1; m < MARKS; m++) {
        char t[8];
        int y = FLOOR - STEP * m;
        snprintf(t, sizeof(t), MARK[m] < 60 ? "%d'" : "%dh", MARK[m] < 60 ? MARK[m] : MARK[m] / 60);
        word(l, t, 698 - lv_text_get_width(t, lv_strlen(t), FONT_BODY, -1), y - 9, 24, -1, color);
        rect(l, 676, y - 1, 719, y + 1, 0, color);
    }
}

static void draw_one(lv_layer_t *l, uint32_t color)
{
    char a[8], b[8];
    draw_marks(l, color);
    if (view == SETTING) {
        bool hours = want >= 60;
        if (want % 60 && hours) snprintf(a, sizeof(a), "%d:%02d", want / 60, want % 60);
        else snprintf(a, sizeof(a), "%d", hours ? want / 60 : want);
        big(l, a, 32, want % 60 && hours ? 310 : 330, want % 60 && hours ? 230 : 290, color);
        word(l, hours ? tr("giờ") : tr("phút"), 38, 440, 112, -3, color);
        return;
    }
    face(shown_s[view], a, b);
    if (!b[0]) { big(l, a, 30, 440, 350, color); return; }
    bool hours = shown_s[view] >= 3600;
    big(l, a, 32, hours ? 310 : 330, hours ? 230 : 290, color);
    big(l, b, 32, hours ? 520 : 565, hours ? 230 : 290, color);
}

static void draw_column(lv_layer_t *l, int i, int x, int n, uint32_t color)
{
    char a[8], b[8];
    int px = n == 2 ? 200 : 142;
    x += n == 2 ? 32 : 24;
    word(l, countdown[i].text, x, 142, 28, 0, color);
    face(shown_s[i], a, b);
    if (!b[0]) { big(l, a, x - 4, n == 2 ? 420 : 370, px, color); return; }
    big(l, a, x - 4, n == 2 ? 320 : 292, shown_s[i] < 3600 ? px : n == 2 ? 112 : 96, color);
    big(l, b, x - 4, n == 2 ? 500 : 418, px, color);
}

/* Trời, nước và đáy của hai cảnh kia, vẽ trong vùng cắt của một cột; chữ thì draw_tank() lo */
static void draw_land(lv_layer_t *l, int x, int w, int y, const look_t *c, int n)
{
    const land_t *g = land();
    rect(l, x, 0, x + w - 1, y + LAND_EDGE, 0, c->sky[0]);
    if (n == 1) { land_sun(l, g, 560, y - 10, 90); land_rain(l, g); }
    rect(l, x, y + LAND_EDGE / 2, x + w - 1, BED + LAND_EDGE, 0, c->water[0]);
    land_edge(l, x, y, 1, c->water[0], g->bank);
    if (n == 1) {
        static const int GLINT[4][3] = { { 430, 46, 150 }, { 520, 96, 120 }, { 60, 152, 130 }, { 400, 172, 90 } };
        for (int i = 0; i < 4; i++) if (y + GLINT[i][1] < BED - 30) land_glint(l, g, GLINT[i][0], y + GLINT[i][1], GLINT[i][2]);
        if (y < BED - 60) land_reeds(l, 40, BED, 9, 82, g->tier[3]);
        land_stork(l, 590, y + 4, 105);
    }
    land_tier(l, g, BED + 4, 0, c->bed);
}

static void draw_city(lv_layer_t *l, int x, int w, int y, const look_t *c, int n)
{
    city_water(l, x, y, w, BED, c->water[1]);
    if (n == 1) city_car(l, 588, y - 34, 115, c->water[0]);
    rect(l, x, BED, x + w - 1, 719, 0, c->bed);
    if (x) city_shade(l, x, 0, 2, 720, 0xffffff, 25);
}

/* Một cột nước rộng w; chữ đổi màu đúng tại mặt nước */
static void draw_tank(lv_layer_t *l, int i, int x, int w, int y, const look_t *c, int n)
{
    lv_area_t old = l->_clip_area, col = old;
    col.x1 = LV_MAX(old.x1, x);
    col.x2 = LV_MIN(old.x2, x + w - 1);
    if (col.x1 > col.x2) return;
    l->_clip_area = col;
    bool bay = theme_get() == THEME_BAY;
    if (bay) rect(l, x, 0, x + w - 1, y + 2, 0, c->sky[0]);
    else (land_on() ? draw_land : draw_city)(l, x, w, y, c, n);
    l->_clip_area.y2 = LV_MIN(col.y2, y + 2);
    if (l->_clip_area.y1 <= l->_clip_area.y2) {
        if (n == 1 && bay) for (int k = 1; k < 3; k++) {
            int r = k == 1 ? 300 : 175;
            rect(l, BOAT_X - r, y - r, BOAT_X + r - 1, y + r - 1, LV_RADIUS_CIRCLE, c->sky[k]);
        }
        if (n == 1) draw_one(l, c->up);
        else draw_column(l, i, x, n, c->up);
    }
    l->_clip_area = col;
    if (bay) {
        lv_draw_image_dsc_t d;
        lv_draw_image_dsc_init(&d);
        if (n == 1 && boat) {
            d.src = boat;
            lv_area_t a = { BOAT_X - BOAT / 2, y - 116, BOAT_X + BOAT / 2 - 1, y - 116 + BOAT - 1 };
            lv_draw_image(l, &d, &a);
        }
        d.src = wave_strip();
        d.recolor = lv_color_hex(c->water[0]);
        d.recolor_opa = LV_OPA_COVER;
        lv_area_t a = { x, y - WAVE / 2, x + WAVE_W - 1, y + WAVE / 2 - 1 };
        lv_draw_image(l, &d, &a);
        rect(l, x, y + WAVE / 2, x + w - 1, LV_MIN(y + 43, BED - 1), 0, c->water[0]);
        rect(l, x, y + 44, x + w - 1, LV_MIN(y + 129, BED - 1), 0, c->water[1]);
        rect(l, x, y + 130, x + w - 1, BED - 1, 0, c->water[2]);
    }
    l->_clip_area.y1 = LV_MAX(col.y1, y);
    l->_clip_area.y2 = LV_MIN(col.y2, BED - 1);
    if (l->_clip_area.y1 <= l->_clip_area.y2) {
        if (n == 1) draw_one(l, c->in);
        else draw_column(l, i, x, n, c->in);
    }
    l->_clip_area = col;
    if (bay) rect(l, x, BED, x + w - 1, 719, 0, c->bed);
    l->_clip_area = old;
}

static const look_t *look_of(int i)
{
    static look_t out;
    bool held = view != SETTING && countdown[i].held;
    if (theme_get() == THEME_BAY) return held ? &HELD : &LOOK[i];
    if (city_on()) {                          /* water: màu sáng của nút và xe, rồi màu nhuốm tấm kính */
        static const uint32_t GLASS[COUNTDOWNS] = { 0x3fa587, 0x2468a6, 0x6a4fc0 };
        out = (look_t){ { 0 }, { held ? 0xb9c4cf : LOOK[i].water[0], held ? 0x5f6b78 : GLASS[i] }, 0x0d1422, 0xffffff, 0xffffff, 0x1a1530 };
        return &out;
    }
    const land_t *c = land();                 /* mặt nước, lúa chín, mạ non */
    const uint32_t field[COUNTDOWNS] = { c->water, c->ripe, c->tier[1] }, text[COUNTDOWNS] = { land_wet(c), LAND_DARK, land_ink(c, 1) };
    uint32_t water = held ? scene_mix(field[i], 0x808a86, 60) : field[i], in = held ? LAND_DARK : text[i];
    out = (look_t){ { c->sky[view == ALL ? i : 0], 0, c->tier[5] }, { water }, c->tier[7], c->ink, in, in };
    if (view != ALL && !held) { out.water[1] = c->ripe; out.key = LAND_DARK; }
    else out.water[1] = water;
    return &out;
}

static int free_slot(void)
{
    int i = 0;
    while (i < COUNTDOWNS - 1 && countdown[i].on) i++;
    return i;
}

static void draw(lv_event_t *e)
{
    lv_layer_t *l = lv_event_get_layer(e);
    int n = countdown_count(), x = 0;
    if (view == SETTING) draw_tank(l, 0, 0, 720, level(want * 60), look_of(free_slot()), 1);
    else if (view >= 0) draw_tank(l, view, 0, 720, shown_y[view], look_of(view), 1);
    else for (int i = 0; i < COUNTDOWNS; i++) {
        if (!countdown[i].on) continue;
        draw_tank(l, i, x, 720 / n, shown_y[i], look_of(i), n);
        x += 720 / n;
    }
}

/* ---- thao tác ---- */

static int state(void)
{
    int s = 0;
    for (int i = 0; i < COUNTDOWNS; i++) s |= countdown[i].on << i | (countdown[i].on && countdown[i].held) << (i + COUNTDOWNS);
    return s;
}

static int first_view(void)
{
    return countdown_count() > 1 ? ALL : countdown_count() ? countdown_next() : SETTING;
}

/* Dựng lại ở nhịp timer kế tiếp, vì nút đang bấm nằm trên màn sắp bị xóa */
static void go(int v) { view = v; stale = true; lv_timer_ready(timer); }

static void back(lv_event_t *e)
{
    (void)e;
    int n = countdown_count();
    if ((view == SETTING && n) || (view >= 0 && n > 1)) go(first_view());
    else screen_open(&screen_home);
}

static void add(lv_event_t *e) { (void)e; want = 10; go(SETTING); }

static void start(lv_event_t *e)
{
    (void)e;
    int i = countdown_start(want * 60, tr("Hẹn giờ"));
    go(i < 0 ? ALL : i);
}

static void cancel(lv_event_t *e) { (void)e; countdown_cancel(view); go(first_view()); }
static void more(lv_event_t *e) { (void)e; countdown_set(view, LV_MIN(countdown_left(view) + 60, COUNTDOWN_MAX)); lv_timer_ready(timer); }
static void hold(lv_event_t *e) { countdown_hold((int)(intptr_t)lv_event_get_user_data(e)); go(view); }

static void touch(lv_event_t *e)
{
    lv_point_t p;
    lv_event_code_t code = lv_event_get_code(e);
    lv_indev_get_point(lv_indev_active(), &p);
    if (view == ALL) {
        if (code != LV_EVENT_CLICKED) return;
        int k = p.x * countdown_count() / 720;
        for (int i = 0; i < COUNTDOWNS; i++) if (countdown[i].on && k-- == 0) { go(i); return; }
        return;
    }
    if (code == LV_EVENT_PRESSED) { finger.from = p.y; finger.moved = false; }
    if (code != LV_EVENT_PRESSING || (view >= 0 && !countdown[view].on)) return;
    if (!finger.moved) {
        if (LV_ABS(p.y - finger.from) <= 12) return;
        finger.moved = true;
        finger.offset = level(view == SETTING ? want * 60 : countdown_left(view)) - p.y;
    }
    int min = minutes_at(p.y + finger.offset);
    if (view >= 0 && min * 60 != countdown_left(view)) countdown_set(view, min * 60);
    if (view == SETTING && min != want) { want = min; lv_obj_invalidate(page); }
    lv_timer_ready(timer);
}

/* ---- dựng màn ---- */

static void button(int x, int w, uint32_t bg, uint32_t color, const char *icon, const char *text, lv_event_cb_t cb, int arg)
{
    lv_obj_t *b = stage_button(page, x, 608, w, 92, lv_color_hex(bg), NULL);
    if (city_on()) city_glass(b, icon ? bg : 0xffffff, icon);
    lv_obj_add_event_cb(b, cb, LV_EVENT_CLICKED, (void *)(intptr_t)arg);
    lv_obj_set_flex_flow(b, LV_FLEX_FLOW_ROW);
    lv_obj_set_flex_align(b, LV_FLEX_ALIGN_CENTER, LV_FLEX_ALIGN_CENTER, LV_FLEX_ALIGN_CENTER);
    lv_obj_set_style_pad_column(b, 12, 0);
    if (icon) lbl(b, icon_font(48), lv_color_hex(color), 0, 0, icon_utf8(icon));
    if (text) lbl(b, fonts_make(32), lv_color_hex(color), 0, 0, text);
}

static void ring_time(char *out, size_t cap)
{
    time_t t = time(NULL) + (view == SETTING ? want * 60 : countdown_left(view));
    struct tm tm;
    localtime_r(&t, &tm);
    if (view >= 0 && countdown[view].held) snprintf(out, cap, tr("đang dừng"));
    else if (tm.tm_year + 1900 < 2024) out[0] = 0;            /* chưa có giờ NTP/RTC */
    else snprintf(out, cap, tr("reo lúc %02d:%02d"), tm.tm_hour, tm.tm_min);
}

static void build_header(void)
{
    const char *name = view >= 0 ? countdown[view].text : tr("Hẹn giờ");
    bool room = view != SETTING && countdown_count() < COUNTDOWNS;
    lv_obj_set_style_text_color(page, city_on() ? lv_color_white() : land_on() ? lv_color_hex(land()->ink) : STAGE_INK, 0);
    header_btn(page, 8, 8, "chevron-left", back);
    int width = LV_MIN(lv_text_get_width(name, lv_strlen(name), FONT_TITLE, 0) + 2, 260);
    lv_obj_t *l = ink(text_at(page, FONT_TITLE, C_TEXT, 92, 62, name));
    lv_label_set_long_mode(l, LV_LABEL_LONG_DOT);
    lv_obj_set_size(l, width, FONT_TITLE->line_height);
    sub_lbl = ink(text_at(page, FONT_BODY, C_TEXT, 92 + width + 14, 62, ""));
    lv_obj_set_style_text_opa(sub_lbl, 204, 0);
    mic_btn = wake_mic(page, room ? 544 : 624);
    lv_obj_set_y(mic_btn, 8);
    if (room) header_btn(page, 624, 8, "plus", add);
}

static void build(void)
{
    lv_obj_clean(root_obj);
    built = state();
    stale = false;
    if (city_on()) city_back(root_obj, (city_t){ .clear = 720, .dim = 42 });
    page = box(root_obj, 720, 720, lv_color_black());
    lv_obj_set_style_radius(page, 0, 0);
    lv_obj_set_style_bg_opa(page, 0, 0);
    lv_obj_add_event_cb(page, draw, LV_EVENT_DRAW_MAIN, NULL);
    lv_obj_t *hit = box(page, 720, BED - 96, lv_color_black());
    lv_obj_set_style_bg_opa(hit, 0, 0);
    lv_obj_set_y(hit, 96);
    lv_obj_add_event_cb(hit, touch, LV_EVENT_ALL, NULL);
    build_header();
    if (view == SETTING) {
        const look_t *c = look_of(free_slot());
        button(24, 672, c->water[land_on()], c->key, "play", tr("Bắt đầu"), start, 0);
    } else if (view >= 0) {
        const look_t *c = look_of(view);
        uint32_t text = land_on() ? land()->ink : 0xfff3e2;
        button(24, 214, c->sky[2], text, NULL, tr("Hủy"), cancel, 0);
        button(253, 214, c->sky[2], text, NULL, tr("+1 phút"), more, 0);
        button(482, 214, c->water[land_on()], c->key, countdown[view].held ? "play" : "pause", NULL, hold, view);
    } else {
        int w = 720 / countdown_count(), x = 0;
        for (int i = 0; i < COUNTDOWNS; i++) {
            if (!countdown[i].on) continue;
            button(x + 16, w - 32, look_of(i)->water[0], look_of(i)->key, countdown[i].held ? "play" : "pause", NULL, hold, i);
            x += w;
        }
    }
}

static void redraw(int x, int w)
{
    lv_area_t a = { x, 100, x + w - 1, BED - 1 };
    lv_obj_invalidate_area(page, &a);
}

static void tick(lv_timer_t *t)
{
    (void)t;
    int now = state(), on = (1 << COUNTDOWNS) - 1, x = 0;
    if ((now ^ built) & on && !stale) {       /* có cái vừa hết giờ, hoặc vừa đặt bằng giọng nói */
        bool added = now & ~built & on;
        if (added || (view != SETTING && (view == ALL || !countdown[view].on))) view = first_view();
    }
    if (now != built) stale = true;
    for (int i = 0; i < COUNTDOWNS; i++) {
        if (!countdown[i].on) continue;
        int s = countdown_left(i), y = level(s), w = view == ALL ? 720 / countdown_count() : 720;
        if (!stale && (view == ALL || view == i)) {
            if (y != shown_y[i]) redraw(x, w);                       /* thuyền và mặt nước dời chỗ */
            else if (s != shown_s[i]) redraw(x, view == ALL ? w : 474);
            x += view == ALL ? w : 0;
        }
        shown_s[i] = s;
        shown_y[i] = y;
    }
    if (stale) build();
    char text[32] = "";
    if (view != ALL) ring_time(text, sizeof(text));
    if (strcmp(text, lv_label_get_text(sub_lbl))) lv_label_set_text(sub_lbl, text);
    wake_mic_update(mic_btn);
}

static void create(lv_obj_t *root)
{
    root_obj = root;
    boat = scene_decode(timer_boat_data, timer_boat_size, true);
    view = first_view();
    want = 10;
    stale = true;
    timer = lv_timer_create(tick, 100, NULL);
    tick(timer);
}

static void destroy(void)
{
    lv_timer_delete(timer);
    if (boat) lv_draw_buf_destroy(boat);
}

static bool busy(void) { return view == SETTING && want != 10; }

const screen_t screen_timer = { .create = create, .destroy = destroy, .ring = { 0x4b9c80, 0x7fe0b8 }, .busy = busy };
