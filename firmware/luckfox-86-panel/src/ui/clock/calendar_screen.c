/* Màn lịch. Tờ ngày: nửa trên ban ngày ghi dương lịch, nửa dưới ban đêm ghi âm lịch với mặt trăng đúng tuần trăng.
 * Cả tháng: hôm nay là mặt trời, rằm là trăng tròn, mùng một là vòng trăng non. Vuốt ngang để đổi ngày, đổi tháng.
 * Thiết kế: docs/giao-dien.md, docs/giao-dien/lich.html */
#include "city.h"
#include "lang.h"
#include "land.h"
#include "lunar.h"
#include "scene.h"
#include "screens.h"
#include "stage.h"
#include "widgets.h"
#include <math.h>
#include <string.h>
#include <time.h>

#define HORIZON 436
#define MOON_X 575
#define MOON_Y 578
#define MOON_R 112
#define MOON (2 * MOON_R + 2)
#define COL 96
#define GRID_X 24
#define GRID_Y 150

#define CREAM 0xfff3e2
#define DARK 0x1a1530
#define CORAL 0xff9a8c
#define SUN 0xff8d5c
#define FULL 0xefe6c6

typedef struct { uint32_t bg, sun, ink, pill; } look_t;
static const look_t PAPER = { CREAM, 0xffdf9f, DARK, DARK }, HOLIDAY = { 0xc23a3f, 0xd1504c, CREAM, 0x8f2730 },
                    PAPER_NIGHT = { 0x2e2552, 0x3a2f64, CREAM, 0x483b78 }, HOLIDAY_NIGHT = { 0x4a1a2b, 0x5e2233, CORAL, 0x6d2a3b };

/* Ruộng bậc thang: nửa trên là ruộng buổi sáng, ban đêm là ruộng buổi chiều; ngày nghỉ chữ đỏ. [đêm][nghỉ] */
static const look_t FIELD[2][2] = { { { 0xe6f2c4, 0xf6e9a0, LAND_DARK, 0x2f7a3c }, { 0xe6f2c4, 0xf6e9a0, 0xa8262d, 0xa8262d } },
                                    { { 0x5a2230, 0x7a2f33, CREAM, 0xb04e36 }, { 0x5a2230, 0x7a2f33, CORAL, 0xb04e36 } } };
static const look_t STREET[2] = { { 0, 0, 0xffffff, 0x33415c }, { 0, 0, CORAL, 0x6d2a3b } };            /* Thành phố */

static lv_obj_t *root_obj, *page, *mic_btn, *pill, *sub_lbl;
static lv_timer_t *timer;
static int today, day, month;                 /* month: năm * 12 + tháng - 1, tháng đang xem */
static bool grid, night, stale;
static const look_t *look;
static uint8_t moon[MOON * MOON];
static lv_image_dsc_t moon_dsc;

static int month_of(int d) { date_t s = day_solar(d); return s.y * 12 + s.m - 1; }
static int month_start(int m) { return day_number(m / 12, m % 12 + 1, 1); }

static void read_clock(void)
{
    time_t t = time(NULL);
    struct tm tm;
    localtime_r(&t, &tm);
    today = day_number(tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday);
    night = scene_for(tm.tm_hour, SKY_CLEAR) == SCENE_NIGHT;
}

/* ---- vẽ ---- */

static void disc(lv_layer_t *l, int x, int y, int r, uint32_t color)
{
    lv_draw_rect_dsc_t d;
    lv_draw_rect_dsc_init(&d);
    d.bg_color = lv_color_hex(color);
    d.radius = LV_RADIUS_CIRCLE;
    lv_area_t a = { x - r, y - r, x + r - 1, y + r - 1 };
    lv_draw_rect(l, &d, &a);
}

/* Phần sáng của mặt trăng: đầu tháng sáng từ mép phải, sau rằm khuyết dần từ mép phải */
static void make_moon(int d)
{
    float phase = ((float)d - 0.24f) / 29.53f, edge = cosf(6.2832f * phase);
    bool full = fabsf(phase - 0.5f) < 0.03f, waxing = phase < 0.5f;
    for (int r = 0; r < MOON; r++) for (int c = 0; c < MOON; c++) {
        float x = (float)c + 0.5f - MOON / 2.0f, y = (float)r + 0.5f - MOON / 2.0f, half = sqrtf(LV_MAX(MOON_R * MOON_R - y * y, 0.0f));
        float a = LV_CLAMP(0.0f, MOON_R - sqrtf(x * x + y * y) + 0.5f, 1.0f);
        if (!full) a *= LV_CLAMP(0.0f, (waxing ? x : -x) - edge * half + 0.5f, 1.0f);
        moon[r * MOON + c] = (uint8_t)(a * 255);
    }
}

static void draw_moon(lv_layer_t *l, uint32_t dark, uint32_t light)
{
    disc(l, MOON_X, MOON_Y, MOON_R, dark);
    lv_draw_image_dsc_t m;
    lv_draw_image_dsc_init(&m);
    m.src = &moon_dsc;
    m.recolor = lv_color_hex(light);
    m.recolor_opa = LV_OPA_COVER;
    lv_area_t a = { MOON_X - MOON / 2, MOON_Y - MOON / 2, MOON_X + MOON / 2 - 1, MOON_Y + MOON / 2 - 1 };
    lv_draw_image(l, &m, &a);
}

static void draw_field(lv_layer_t *l)
{
    const land_t *up = land_of(night ? SCENE_DUSK : SCENE_DAY), *down = land_of(SCENE_NIGHT);
    disc(l, 600, 300, 250, look->sun);
    disc(l, 600, 300, 120, night ? 0xb04e36 : 0xffe07a);
    land_tier(l, up, 408, 0, up->tier[1]);
    land_tier(l, up, 422, 1, up->tier[3]);
    land_tier(l, down, HORIZON, 0, down->sky[1]);
    for (int i = 0; i < 18; i++) disc(l, 440 + i * 97 % 270, 456 + i * 83 % 220, i % 5 ? 2 : 3, 0x9fc4b4);
    draw_moon(l, down->sky[3], down->sun);
    land_tier(l, down, 698, 1, down->tier[2]);
}

static void draw_day(lv_layer_t *l)
{
    if (land_on()) { draw_field(l); return; }
    if (city_on()) { draw_moon(l, 0x2b3350, 0xe8ecff); return; }
    static const uint16_t STAR[][3] = { { 330, 468, 3 }, { 402, 490, 2 }, { 452, 458, 2 }, { 488, 520, 3 }, { 470, 690, 2 }, { 676, 462, 2 }, { 702, 540, 3 }, { 690, 668, 2 } };
    lv_area_t old = l->_clip_area;
    l->_clip_area.y2 = LV_MIN(old.y2, HORIZON - 1);
    if (l->_clip_area.y1 <= l->_clip_area.y2) disc(l, MOON_X, HORIZON, 260, look->sun);
    l->_clip_area = old;
    l->_clip_area.y1 = LV_MAX(old.y1, HORIZON);
    if (l->_clip_area.y1 <= l->_clip_area.y2) {
        lv_draw_rect_dsc_t d;
        lv_draw_rect_dsc_init(&d);
        d.bg_color = lv_color_hex(0x0b112b);
        lv_area_t sea = { 0, HORIZON, 719, 719 };
        lv_draw_rect(l, &d, &sea);
        disc(l, MOON_X, MOON_Y, 300, 0x111a3e);
        disc(l, MOON_X, MOON_Y, 196, 0x1a2755);
        for (size_t i = 0; i < sizeof(STAR) / sizeof(STAR[0]); i++) disc(l, STAR[i][0], STAR[i][1], STAR[i][2], 0xaeb9ec);
        draw_moon(l, 0x2b3868, FULL);
    }
    l->_clip_area = old;
}

static void draw(lv_event_t *e)
{
    lv_layer_t *l = lv_event_get_layer(e);
    if (!grid) { draw_day(l); return; }
    if (city_on()) return;
    const land_t *c = land_of(SCENE_NIGHT);
    disc(l, 720, 0, 620, land_on() ? c->sky[1] : 0x111a3e);
    disc(l, 720, 0, 400, land_on() ? c->sky[2] : 0x1a2755);
}

/* ---- thao tác ---- */

/* Dựng lại ở nhịp timer kế tiếp, vì nút đang bấm nằm trên màn sắp bị xóa */
static void refresh(void) { stale = true; lv_timer_ready(timer); }

static void back(lv_event_t *e)
{
    (void)e;
    if (!grid) { screen_open(&screen_home); return; }
    grid = false;
    refresh();
}

static void open_grid(lv_event_t *e) { (void)e; grid = true; month = month_of(day); refresh(); }
static void go_today(lv_event_t *e) { (void)e; day = today; month = month_of(today); refresh(); }

static int row_height(int cells) { return cells > 35 ? 90 : cells > 28 ? 108 : 124; }

static void touch(lv_event_t *e)
{
    static lv_point_t from;
    lv_point_t p;
    lv_indev_get_point(lv_indev_active(), &p);
    if (lv_event_get_code(e) == LV_EVENT_PRESSED) { from = p; return; }
    int dx = p.x - from.x, dy = p.y - from.y;
    if (LV_ABS(dx) > 50 && LV_ABS(dx) > LV_ABS(dy)) {
        int step = dx < 0 ? 1 : -1;
        if (grid) month = LV_CLAMP(1901 * 12, month + step, 2099 * 12 + 10);          /* khoảng tính đúng âm lịch */
        else day = LV_CLAMP(day_number(1901, 1, 1), day + step, day_number(2099, 11, 30));
        refresh();
    } else if (grid && LV_ABS(dx) < 20 && LV_ABS(dy) < 20 && p.y >= GRID_Y) {
        int a = month_start(month), n = month_start(month + 1) - a, skip = a % 7;
        int i = (p.y - GRID_Y) / row_height(skip + n) * 7 + LV_CLAMP(0, (p.x - GRID_X) / COL, 6) - skip;
        if (i < 0 || i >= n) return;
        day = a + i;
        grid = false;
        refresh();
    }
}

/* ---- dựng màn ---- */

static lv_obj_t *word(int px, uint32_t color, int x, int baseline, int space, const char *t)
{
    lv_obj_t *l = text_at(page, fonts_make(px), lv_color_hex(color), x, baseline, t);
    lv_obj_set_style_text_letter_space(l, space, 0);
    return l;
}

static void build_day(void)
{
    static const char *const NAME[][2] = { { "Thứ", "hai" }, { "Thứ", "ba" }, { "Thứ", "tư" }, { "Thứ", "năm" }, { "Thứ", "sáu" }, { "Thứ", "bảy" }, { "Chủ", "nhật" } };
    char t[80], name[48];
    date_t s = day_solar(day), l = day_lunar(day);
    uint32_t ink_color = look->ink;
    make_moon(l.d);
    lv_snprintf(t, sizeof(t), "%d", s.d);
    word(392, ink_color, 22, 398, -22, t);
    for (int i = 0; i < 2; i++) {
        lv_obj_t *w = word(64, ink_color, 444, i ? 394 : 322, -2, tr(NAME[day % 7][i]));
        lv_obj_set_width(w, 250);
        lv_obj_set_style_text_align(w, LV_TEXT_ALIGN_RIGHT, 0);
    }
    lv_snprintf(t, sizeof(t), "%d", l.d);
    word(150, CREAM, 34, 572, -7, t);
    int x = l.d > 9 ? 224 : 140;
    lv_obj_set_style_text_opa(text_at(page, FONT_BODY, lv_color_hex(CREAM), x, 526, tr("âm lịch")), 191, 0);
    lunar_day_name(day, name, sizeof(name));
    lv_snprintf(t, sizeof(t), tr("ngày %s"), name);
    word(26, CREAM, x, 566, 0, t);
    lunar_year_name(l.y, name, sizeof(name));
    lv_snprintf(t, sizeof(t), tr("tháng %s%s, %s"), lunar_month(l.m), l.leap ? tr(" nhuận") : "", name);
    squeeze(text_at(page, FONT_TITLE, lv_color_hex(CREAM), 40, 624, t), 415);     /* bên phải là mặt trăng */
    bool on = day_note(day, today, t, sizeof(t));
    lv_obj_t *note = squeeze(text_at(page, FONT_TITLE, lv_color_hex(on ? 0xffc15a : CREAM), 40, 682, t), 415);
    if (!on) lv_obj_set_style_text_opa(note, 191, 0);
}

static void centered(const lv_font_t *f, uint32_t color, int x, int baseline, bool faint, const char *t)
{
    lv_obj_t *l = text_at(page, f, lv_color_hex(color), x - COL / 2, baseline, t);
    lv_obj_set_width(l, COL);
    lv_obj_set_style_text_align(l, LV_TEXT_ALIGN_CENTER, 0);
    if (faint) lv_obj_set_style_text_opa(l, 191, 0);
}

static lv_obj_t *mark(int x, int y, int r, uint32_t color)
{
    lv_obj_t *o = box(page, 2 * r, 2 * r, lv_color_hex(color));
    lv_obj_set_pos(o, x - r, y - r);
    lv_obj_set_style_radius(o, LV_RADIUS_CIRCLE, 0);
    lv_obj_remove_flag(o, LV_OBJ_FLAG_CLICKABLE);
    return o;
}

static void build_cell(int d, int number, int x, int y)
{
    char t[48];
    date_t l = day_lunar(d);
    day_kind_t kind = day_event(d, t, sizeof(t));
    bool now = d == today, off = kind == DAY_OFF, full = l.d == 15, sunday = d % 7 == 6, on = now || off || full;
    if (on) mark(x, y, 43, now ? SUN : off ? 0xc23a3f : FULL);
    else if (l.d == 1) {
        lv_obj_t *ring = mark(x, y, 43, 0);
        lv_obj_set_style_bg_opa(ring, 0, 0);
        lv_obj_set_style_border_width(ring, 3, 0);
        lv_obj_set_style_border_color(ring, lv_color_hex(0x7f8cc4), 0);
    }
    uint32_t color = now ? DARK : off ? CREAM : full ? (sunday ? 0xa8262d : DARK) : sunday ? CORAL : CREAM;
    lv_snprintf(t, sizeof(t), "%d", number);
    centered(fonts_make(38), color, x, y + 8, false, t);
    if (l.d == 1 || number == 1) lv_snprintf(t, sizeof(t), "%d/%d", l.d, l.m);
    else lv_snprintf(t, sizeof(t), "%d", l.d);
    centered(FONT_SMALL, color, x, y + 32, !on, t);
    if (kind == DAY_EVENT) mark(x + 30, y - 25, 6, now || full ? 0xc23a3f : 0xffc15a);
}

static void build_grid(void)
{
    static const char *const NAME[] = { "T2", "T3", "T4", "T5", "T6", "T7", "CN" };
    int a = month_start(month), n = month_start(month + 1) - a, skip = a % 7, h = row_height(skip + n);
    for (int i = 0; i < 7; i++) centered(FONT_BODY, i == 6 ? CORAL : CREAM, GRID_X + COL * i + COL / 2, 136, true, tr(NAME[i]));
    for (int i = 0; i < n; i++) build_cell(a + i, i + 1, GRID_X + (skip + i) % 7 * COL + COL / 2, GRID_Y + (skip + i) / 7 * h + h / 2);
}

static void build_header(void)
{
    char t[80], first[24], last[24];
    int m = grid ? month : month_of(day), x;
    bool away = grid ? month != month_of(today) : day != today;
    header_btn(page, 8, 8, "chevron-left", back);
    if (lang_get() == LANG_EN) lv_snprintf(t, sizeof(t), "%.3s %d", month_en(m % 12 + 1), m / 12);
    else lv_snprintf(t, sizeof(t), "Tháng %d, %d", m % 12 + 1, m / 12);
    lv_obj_t *title = ink(text_at(page, FONT_TITLE, C_TEXT, 92, 62, t));
    lv_obj_update_layout(title);
    x = 92 + lv_obj_get_width(title) + 16;
    pill = sub_lbl = NULL;
    mic_btn = wake_mic(page, !grid || away ? 544 : 624);
    lv_obj_set_y(mic_btn, 8);
    if (grid) {
        date_t l = day_lunar(month_start(m)), e = day_lunar(month_start(m + 1) - 1);
        lv_snprintf(first, sizeof(first), "%s%s", lunar_month(l.m), l.leap ? tr(" nhuận") : "");
        lv_snprintf(last, sizeof(last), "%s%s", lunar_month(e.m), e.leap ? tr(" nhuận") : "");
        if (strcmp(first, last)) lv_snprintf(t, sizeof(t), tr("tháng %s – %s âm"), first, last);
        else lv_snprintf(t, sizeof(t), tr("tháng %s âm"), first);
        sub_lbl = ink(text_at(page, FONT_SMALL, C_TEXT, x, 62, t));
        lv_label_set_long_mode(sub_lbl, LV_LABEL_LONG_DOT);
        lv_obj_set_height(sub_lbl, FONT_SMALL->line_height);
        lv_obj_set_style_text_opa(sub_lbl, 191, 0);
        if (away) header_btn(page, 624, 8, "calendar-today", go_today);
        return;
    }
    header_btn(page, 624, 8, "calendar-month", open_grid);
    if (!away) return;
    pill = stage_button(page, 0, 24, 166, 54, lv_color_hex(look->pill), go_today);
    lv_obj_set_style_radius(pill, 27, 0);
    lv_obj_center(lbl(pill, fonts_make(26), lv_color_hex(CREAM), 0, 0, tr("Hôm nay")));
}

static void place_header(void)
{
    bool mic = wake_mic_update(mic_btn);
    if (pill) lv_obj_set_x(pill, mic ? 370 : 450);
    if (sub_lbl) lv_obj_set_width(sub_lbl, (mic ? lv_obj_get_style_x(mic_btn, 0) : month != month_of(today) ? 624 : 700) - lv_obj_get_style_x(sub_lbl, 0));
}

static void build(void)
{
    char t[48];
    bool red = day % 7 == 6 || day_event(day, t, sizeof(t)) == DAY_OFF;
    look = night ? (red ? &HOLIDAY_NIGHT : &PAPER_NIGHT) : red ? &HOLIDAY : &PAPER;
    if (land_on()) look = &FIELD[night][red];
    if (city_on()) look = &STREET[red];
    stale = false;
    lv_obj_clean(root_obj);
    if (city_on()) city_back(root_obj, grid ? (city_t){ .side = true, .tint = 0x0b1020, .opa = 25 } : (city_t){ .clear = HORIZON, .from = 60, .dim = 32, .night = HORIZON });
    page = box(root_obj, 720, 720, lv_color_hex(!grid ? look->bg : land_on() ? land_of(SCENE_NIGHT)->sky[0] : 0x0b112b));
    if (city_on()) lv_obj_set_style_bg_opa(page, 0, 0);
    lv_obj_set_style_radius(page, 0, 0);
    lv_obj_set_style_text_color(page, lv_color_hex(grid ? CREAM : look->ink), 0);
    lv_obj_add_event_cb(page, draw, LV_EVENT_DRAW_MAIN, NULL);
    lv_obj_add_event_cb(page, touch, LV_EVENT_PRESSED, NULL);
    lv_obj_add_event_cb(page, touch, LV_EVENT_RELEASED, NULL);
    if (grid) build_grid();
    else build_day();
    build_header();
}

static void tick(lv_timer_t *t)
{
    (void)t;
    int old = today;
    bool was = night;
    read_clock();
    if (today != old) {                       /* qua nửa đêm: đang xem hôm nay thì sang ngày mới */
        if (day == old) day = today;
        stale = true;
    }
    if (stale || night != was) build();
    place_header();
}

static void create(lv_obj_t *root)
{
    root_obj = root;
    moon_dsc = (lv_image_dsc_t){ .header = { .magic = LV_IMAGE_HEADER_MAGIC, .cf = LV_COLOR_FORMAT_A8, .w = MOON, .h = MOON, .stride = MOON },
                                 .data_size = sizeof(moon), .data = moon };
    read_clock();
    day = today;
    grid = false;
    stale = true;
    timer = lv_timer_create(tick, 500, NULL);
    tick(timer);
}

static void destroy(void) { lv_timer_delete(timer); }

const screen_t screen_calendar = { .create = create, .destroy = destroy, .ring = { 0xc9623a, 0xff8d5c } };
