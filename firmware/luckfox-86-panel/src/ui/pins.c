#include "pins.h"
#include "countdown.h"
#include "demo.h"
#include "gauge.h"
#include "home.h"
#include "home_data.h"
#include "quiet.h"
#include "reminder.h"
#include "screens.h"
#include "storage.h"
#include "voice.h"
#include "widgets.h"
#include <stdio.h>
#include <string.h>

#define DARK 0x1a1530
#define CREAM 0xfff3e2
#define OFF 0x30294f
#define MINT 0x7fe0b8

typedef enum { VOLUME, BRIGHT, TIMER, WAKE, REST, MUSIC, WEATHER, REMINDER, NEWS, QUIET, COUNT } pin_t;
static const struct { const char *name, *icon; uint32_t color; int w, h; } PIN[COUNT] = {
    [VOLUME]   = { "Âm lượng", "volume-high", 0x8fd3ff, 1, 4 },
    [BRIGHT]   = { "Độ sáng", "brightness-6", 0xffc15a, 1, 4 },
    [TIMER]    = { "Hẹn nhanh", "timer-sand", MINT, 2, 2 },
    [WAKE]     = { "Alexa", "microphone", 0x8fd3ff, 1, 1 },
    [REST]     = { "Nghỉ màn", "weather-night", 0xa78bff, 1, 1 },
    [MUSIC]    = { "Nhạc", "music", 0xff7a7f, 2, 1 },
    [WEATHER]  = { "Thời tiết", "weather-pouring", 0x8fd3ff, 2, 1 },
    [REMINDER] = { "Lời nhắc", "bell", 0xffc15a, 2, 1 },
    [NEWS]     = { "Tin tức", "newspaper-variant", 0xfff3e2, 2, 1 },
    [QUIET]    = { "Im lặng", "moon-waning-crescent", 0xa78bff, 1, 1 },
};
#define DEFAULT_PINS ((1 << WEATHER) - 1)

static lv_obj_t *grid, *wake_tile, *quiet_tile, *count_tile, *count_lbl, *count_name, *play_icon, *line[COUNT];
static int built;                             /* bit COUNT: đang đếm giờ; COUNT + 1: còn từ một giờ, số dài hơn */

static int pinned(void) { return store_get_int("pins", DEFAULT_PINS) & ((1 << COUNT) - 1); }

/* Xếp lần lượt vào ô trống đầu tiên, từ trên xuống, trái sang phải. at[i] = hàng * 4 + cột. false = không đủ chỗ */
static bool pack(int mask, int at[COUNT])
{
    unsigned used = 0;
    for (int i = 0; i < COUNT; i++) {
        if (!(mask >> i & 1)) continue;
        int k = 0;
        for (; k < 16; k++) {
            unsigned need = 0;
            if (k % 4 + PIN[i].w > 4 || k / 4 + PIN[i].h > 4) continue;
            for (int r = 0; r < PIN[i].h; r++) need |= ((1u << PIN[i].w) - 1) << (k + 4 * r);
            if (used & need) continue;
            used |= need;
            break;
        }
        if (k == 16) return false;
        at[i] = k;
    }
    return true;
}

/* ---- hẹn giờ nhanh ---- */

static void start_timer(lv_event_t *e)
{
    countdown_start((int)(intptr_t)lv_event_get_user_data(e) * 60, "Hẹn giờ");
    pins_update();
}

static void open_timer(lv_event_t *e) { (void)e; screen_open(&screen_timer); }

static void draw_left(lv_event_t *e)
{
    lv_area_t part;
    int i = countdown_next();
    if (i < 0) return;
    int total = LV_MAX(countdown[i].total, 1);
    lv_obj_get_coords(lv_event_get_target_obj(e), &part);
    part.y1 = part.y2 + 1 - lv_area_get_height(&part) * LV_MIN(countdown_left(i), total) / total;
    draw_part(e, lv_color_hex(MINT), 28, &part);
}

/* ---- các ô ---- */

static void toggle_wake(lv_event_t *e) { (void)e; voice_set_wake(!voice_wake_enabled()); pins_update(); }
static void toggle_quiet(lv_event_t *e) { (void)e; quiet_set(!quiet_on(), 0, time(NULL)); pins_update(); }
static void rest(lv_event_t *e) { (void)e; screensaver_show(); }
static void open_music(lv_event_t *e) { (void)e; screen_open(&screen_music); }
static void open_weather(lv_event_t *e) { (void)e; weather_open(); }
static void open_reminder(lv_event_t *e) { (void)e; screen_open(&screen_reminder); }
static void pause_music(lv_event_t *e) { (void)e; music_command(MUSIC_PAUSE, 0); }
static void next_music(lv_event_t *e) { (void)e; music_command(MUSIC_NEXT, 0); }
static void open_pick(lv_event_t *e) { (void)e; screen_open(&screen_pick); }

/* Ô w x h tại ô lưới k. SHORT_CLICKED: giữ lâu để mở trang chọn thì không tính là bấm */
static lv_obj_t *tile(int k, int w, int h, uint32_t bg, uint32_t ink_color, lv_event_cb_t cb, int arg)
{
    lv_obj_t *o = box(grid, w * 172 - 15, h * 169 - 14, lv_color_hex(bg));
    lv_obj_set_pos(o, 24 + k % 4 * 515 / 3, 22 + k / 4 * 169);
    lv_obj_set_style_radius(o, 28, 0);
    lv_obj_set_style_text_color(o, lv_color_hex(ink_color), 0);
    lv_obj_add_event_cb(o, open_pick, LV_EVENT_LONG_PRESSED, NULL);
    if (!cb) return o;
    lv_obj_set_style_opa(o, LV_OPA_70, LV_STATE_PRESSED);
    lv_obj_add_event_cb(o, cb, LV_EVENT_SHORT_CLICKED, (void *)(intptr_t)arg);
    return o;
}

static void square(lv_obj_t *o, const char *icon, const char *name)
{
    ink(lbl(o, icon_font(52), C_TEXT, 20, 20, icon_utf8(icon)));
    ink(text_at(o, FONT_BODY, C_TEXT, 22, 131, name));
}

static lv_obj_t *text_line(lv_obj_t *o, int px, int baseline)
{
    lv_obj_t *l = ink(text_at(o, fonts_make(px), C_TEXT, 22, baseline, ""));
    lv_label_set_long_mode(l, LV_LABEL_LONG_DOT);
    lv_obj_set_size(l, 285, fonts_make(px)->line_height);
    return l;
}

static lv_obj_t *music_button(lv_obj_t *o, int x, lv_event_cb_t cb)
{
    lv_obj_t *b = box(o, 84, 84, lv_color_black());
    lv_obj_set_style_bg_opa(b, 0, 0);
    lv_obj_set_pos(b, x, 65);
    lv_obj_set_style_opa(b, LV_OPA_50, LV_STATE_PRESSED);
    lv_obj_add_event_cb(b, cb, LV_EVENT_SHORT_CLICKED, NULL);
    lv_obj_t *i = ink(lbl(b, icon_font(60), C_TEXT, 0, 0, ""));
    lv_obj_center(i);
    return i;
}

static void timer_tiles(int k, bool running, bool hours)
{
    static const int MIN[4] = { 5, 10, 15, 30 };
    if (running) {
        count_tile = tile(k, 2, 2, 0x4b9c80, DARK, open_timer, 0);
        lv_obj_add_event_cb(count_tile, draw_left, LV_EVENT_DRAW_MAIN_END, NULL);
        count_lbl = ink(text_at(count_tile, fonts_make(hours ? 72 : 96), C_TEXT, 20, 112, ""));
        lv_obj_set_style_text_letter_space(count_lbl, -3, 0);
        count_name = text_line(count_tile, 28, 296);
        return;
    }
    for (int i = 0; i < 4; i++) {
        lv_obj_t *o = tile(k + i % 2 + i / 2 * 4, 1, 1, MINT, DARK, start_timer, MIN[i]);
        lv_obj_t *n = ink(text_at(o, fonts_make(80), C_TEXT, 20, 85, ""));
        lv_label_set_text_fmt(n, "%d", MIN[i]);
        lv_obj_set_style_text_letter_space(n, -3, 0);
        ink(text_at(o, FONT_BODY, C_TEXT, 22, 131, "phút"));
    }
}

static void music_tile(int k)
{
    lv_obj_t *o = tile(k, 2, 1, 0xc23a3f, CREAM, open_music, 0);
    line[MUSIC] = text_line(o, 28, 49);
    play_icon = music_button(o, 8, pause_music);
    lv_label_set_text(music_button(o, 102, next_music), icon_utf8("skip-next"));
}

static void info_tile(pin_t p, int k)
{
    lv_obj_t *o = tile(k, 2, 1, PIN[p].color, DARK, p == NEWS ? NULL : p == WEATHER ? open_weather : open_reminder, 0);
    square(o, PIN[p].icon, PIN[p].name);
    line[p] = text_line(o, 28, 57);
    lv_obj_set_x(line[p], 92);
    lv_obj_set_width(line[p], 220);
}

static void build(int mask)
{
    int at[COUNT];
    built = mask;
    lv_obj_clean(grid);
    wake_tile = quiet_tile = count_tile = play_icon = NULL;
    memset(line, 0, sizeof(line));
    if (!(mask & ((1 << COUNT) - 1))) {
        lv_obj_t *t = text_at(grid, FONT_TITLE, lv_color_hex(CREAM), 0, 365, "Giữ lâu để chọn ghim");
        lv_obj_align(t, LV_ALIGN_TOP_MID, 0, lv_obj_get_style_y(t, 0));
    }
    if (!pack(mask & ((1 << COUNT) - 1), at)) return;
    for (int i = 0; i < COUNT; i++) {
        if (!(mask >> i & 1)) continue;
        int k = at[i];
        gauge_t *g = i == VOLUME ? &gauge_volume : &gauge_bright;
        if (i <= BRIGHT) gauge_create(grid, g, 24 + k % 4 * 515 / 3, 22, 157, 662, 28, 46, 68);
        else if (i == TIMER) timer_tiles(k, mask >> COUNT & 1, mask >> (COUNT + 1) & 1);
        else if (i == WAKE) square(wake_tile = tile(k, 1, 1, OFF, CREAM, toggle_wake, 0), PIN[i].icon, PIN[i].name);
        else if (i == QUIET) square(quiet_tile = tile(k, 1, 1, OFF, CREAM, toggle_quiet, 0), PIN[i].icon, PIN[i].name);
        else if (i == REST) square(tile(k, 1, 1, OFF, CREAM, rest, 0), PIN[i].icon, "Nghỉ");
        else if (i == MUSIC) music_tile(k);
        else info_tile(i, k);
    }
}

static void light_up(lv_obj_t *o, pin_t p, bool on)
{
    lv_color_t bg = lv_color_hex(on ? PIN[p].color : OFF);
    if (lv_color_eq(bg, lv_obj_get_style_bg_color(o, 0))) return;
    lv_obj_set_style_bg_color(o, bg, 0);
    lv_obj_set_style_text_color(o, lv_color_hex(on ? DARK : CREAM), 0);
}

void pins_update(void)
{
    char text[160];
    int mask = pinned();
    const reminder_t *r = reminder_next();
    if (!home_data.music.on) mask &= ~(1 << MUSIC);
    if (!home_data.weather.on) mask &= ~(1 << WEATHER);
    if (!r) mask &= ~(1 << REMINDER);
    if (!home_data.news.on) mask &= ~(1 << NEWS);
    int next = countdown_next();
    if (next >= 0) mask |= (countdown_left(next) >= 3600 ? 3 : 1) << COUNT;
    if (mask != built) build(mask);
    if (mask >> VOLUME & 1) gauge_update(&gauge_volume);
    if (mask >> BRIGHT & 1) gauge_update(&gauge_bright);
    if (wake_tile) light_up(wake_tile, WAKE, voice_wake_enabled());
    if (quiet_tile) light_up(quiet_tile, QUIET, quiet_on());
    if (count_tile) {
        countdown_text(next, text, sizeof(text));
        if (strcmp(text, lv_label_get_text(count_lbl))) { lv_label_set_text(count_lbl, text); lv_obj_invalidate(count_tile); }
        countdown_name(next, text, sizeof(text));
        set_text(count_name, text);
    }
    set_text(line[MUSIC], home_data.music.title);
    set_text(play_icon, icon_utf8(home_data.music.paused ? "play" : "pause"));
    lv_snprintf(text, sizeof(text), "%d° %s", home_data.weather.temp, home_data.weather.text);
    set_text(line[WEATHER], text);
    if (r) {
        char when[24], day[16];
        reminder_when(r->at, time(NULL), when, sizeof(when));
        reminder_day(r->at, time(NULL), day, sizeof(day));
        lv_snprintf(text, sizeof(text), "%s %s", when, day[0] ? "" : r->text);   /* có thêm ngày thì hết chỗ cho nội dung */
        set_text(line[REMINDER], text);
    }
    lv_snprintf(text, sizeof(text), "%d tin mới", home_data.news.count);
    set_text(line[NEWS], text);
}

void pins_create(lv_obj_t *page)
{
    grid = lv_obj_create(page);
    lv_obj_remove_style_all(grid);
    lv_obj_set_size(grid, 720, 720);
    lv_obj_remove_flag(grid, LV_OBJ_FLAG_SCROLLABLE);
    lv_obj_add_event_cb(grid, open_pick, LV_EVENT_LONG_PRESSED, NULL);
    built = -1;
    pins_update();
}

/* ---- trang chọn ghim ---- */

static lv_obj_t *pick_title, *pick_tile[COUNT];

static void paint(int i, bool on)
{
    lv_obj_set_style_bg_color(pick_tile[i], lv_color_hex(on ? PIN[i].color : OFF), 0);
    lv_obj_set_style_text_color(pick_tile[i], lv_color_hex(on ? DARK : CREAM), 0);
    lv_obj_t *pin = lv_obj_get_child(pick_tile[i], 0);
    if (on) lv_obj_remove_flag(pin, LV_OBJ_FLAG_HIDDEN);
    else lv_obj_add_flag(pin, LV_OBJ_FLAG_HIDDEN);
}

static void toggle(lv_event_t *e)
{
    int i = (int)(intptr_t)lv_event_get_user_data(e), at[COUNT], mask = pinned() ^ 1 << i;
    bool fits = pack(mask, at);
    lv_label_set_text(pick_title, fits ? "Ghim gì?" : "Hết chỗ rồi");
    if (!fits) return;
    store_set_int("pins", mask);
    paint(i, mask >> i & 1);
}

static void done(lv_event_t *e) { (void)e; home_show(PAGE_PINS); }

static void pick_create(lv_obj_t *root)
{
    lv_obj_t *page = box(root, 720, 720, lv_color_hex(DARK));
    lv_obj_set_style_radius(page, 0, 0);
    pick_title = text_at(page, fonts_make(60), lv_color_hex(CREAM), 40, 91, "Ghim gì?");
    lv_obj_set_style_text_letter_space(pick_title, -2, 0);
    lv_obj_t *ok = box(page, 150, 84, lv_color_hex(0xffc15a));
    lv_obj_set_pos(ok, 546, 28);
    lv_obj_set_style_radius(ok, 30, 0);
    lv_obj_add_event_cb(ok, done, LV_EVENT_CLICKED, NULL);
    lv_obj_center(lbl(ok, FONT_TITLE, lv_color_hex(DARK), 0, 0, "Xong"));
    for (int i = 0; i < COUNT; i++) {
        lv_obj_t *o = pick_tile[i] = box(page, 214, 130, lv_color_hex(OFF));
        lv_obj_set_pos(o, 24 + i % 3 * 229, 136 + i / 3 * 144);
        lv_obj_set_style_radius(o, 28, 0);
        lv_obj_add_event_cb(o, toggle, LV_EVENT_CLICKED, (void *)(intptr_t)i);
        ink(lbl(o, icon_font(30), C_TEXT, 166, 18, icon_utf8("pin")));
        ink(lbl(o, icon_font(52), C_TEXT, 20, 14, icon_utf8(PIN[i].icon)));
        ink(text_at(o, fonts_make(26), C_TEXT, 22, 109, PIN[i].name));
        paint(i, pinned() >> i & 1);
    }
}

const screen_t screen_pick = { .create = pick_create };
