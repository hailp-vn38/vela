#include "pins.h"
#include "countdown.h"
#include "forecast.h"
#include "gauge.h"
#include "glass.h"
#include "home.h"
#include "home_data.h"
#include "lang.h"
#include "music_data.h"
#include "pin_grid.h"
#include "quiet.h"
#include "reminder.h"
#include "screens.h"
#include "voice.h"
#include "widgets.h"
#include <stdio.h>
#include <string.h>

#define DARK 0x1a1530
#define CREAM 0xfff3e2
#define OFF 0x30294f
#define MINT 0x7fe0b8
#define FROST 0x8a93b8                        /* sắc của ô kính đang tắt */

static lv_obj_t *grid, *wake_tile, *quiet_tile, *count_tile, *count_lbl, *count_name, *play_icon, *line[PINS];
static int built, changes;                    /* built: những gì quyết định cách dựng, xem layout() */
static bool editing;
static int gone = -1, gone_cell;              /* mục vừa bỏ, còn hoàn tác được */

/* ---- sửa: mỗi ô có dấu trừ, chạm để bỏ ---- */

static void edit(bool on)
{
    editing = on;
    gone = -1;
    changes++;
}

void pins_edit(void) { edit(true); }

static void hold(lv_event_t *e)
{
    (void)e;
    if (editing) return;
    lv_indev_wait_release(lv_indev_active());  /* nhả tay ra thì không tính là chạm vào ô mới dựng dưới ngón tay */
    edit(true);
    pins_update();
}

/* Trên cột mức, đặt tay rồi ngập ngừng một chút mới kéo là chuyện thường: phải giữ yên lâu hơn */
static void hold_gauge(lv_event_t *e)
{
    static int n;
    gauge_t *g = lv_event_get_user_data(e);
    if (lv_event_get_code(e) == LV_EVENT_LONG_PRESSED) n = 0;
    else if (!g->dragging && ++n == 4) hold(e);
}

static void finish(lv_event_t *e) { (void)e; edit(false); pins_update(); }
static void blank(lv_event_t *e) { if (editing) finish(e); }
static void pick(lv_event_t *e) { pin_pick((int)(intptr_t)lv_event_get_user_data(e)); }

static void drop(lv_event_t *e)
{
    gone = (int)(intptr_t)lv_event_get_user_data(e);
    gone_cell = pin_at[gone];
    pin_set(gone, -1);
    changes++;
    pins_update();
}

static void undo(lv_event_t *e)
{
    (void)e;
    pin_set(gone, gone_cell);
    gone = -1;
    changes++;
    pins_update();
}

/* ---- hẹn giờ nhanh ---- */

static void start_timer(lv_event_t *e)
{
    countdown_start((int)(intptr_t)lv_event_get_user_data(e) * 60, tr("Hẹn giờ"));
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
    draw_part(e, lv_color_hex(MINT), glass_on() ? 66 : LV_OPA_COVER, 28, &part);
}

/* ---- các ô ---- */

static void toggle_wake(lv_event_t *e) { (void)e; voice_set_wake(!voice_wake_enabled()); pins_update(); }
static void toggle_quiet(lv_event_t *e) { (void)e; quiet_set(!quiet_on(), 0, time(NULL)); pins_update(); }
static void rest(lv_event_t *e) { (void)e; screensaver_show(); }
static void open_music(lv_event_t *e) { (void)e; music_open(); }
static void open_weather(lv_event_t *e) { (void)e; weather_open(); }
static void open_reminder(lv_event_t *e) { (void)e; screen_open(&screen_reminder); }
static void pause_music(lv_event_t *e) { (void)e; music_command(MUSIC_PAUSE, 0); }
static void next_music(lv_event_t *e) { (void)e; music_command(MUSIC_NEXT, 0); }
static void open_calendar(lv_event_t *e) { (void)e; screen_open(&screen_calendar); }
static void open_explore(lv_event_t *e) { (void)e; screen_open(&screen_explore); }
static void open_system(lv_event_t *e) { (void)e; system_open(); }

/* Ô w x h tại ô lưới k; lúc sửa thì lưới thấp lại để chừa chỗ cho tiêu đề. SHORT_CLICKED: giữ lâu để sửa thì không tính là bấm */
static lv_obj_t *tile(int k, int w, int h, uint32_t bg, uint32_t ink_color, lv_event_cb_t cb, int arg)
{
    int step = editing ? 140 : 169, gap = editing ? 12 : 14;
    lv_obj_t *o = box(grid, w * 172 - 15, h * step - gap, lv_color_hex(bg));
    lv_obj_set_pos(o, 24 + k % 4 * 515 / 3, (editing ? 136 : 22) + k / 4 * step);
    lv_obj_set_style_radius(o, 28, 0);
    lv_obj_set_style_text_color(o, lv_color_hex(ink_color), 0);
    if (glass_on() && !editing) {
        glass_tile(o, GLASS_PINS, bg == OFF ? FROST : bg, false);
        lv_obj_set_style_text_color(o, lv_color_white(), 0);
    }
    lv_obj_add_event_cb(o, hold, LV_EVENT_LONG_PRESSED, NULL);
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
    lv_obj_add_event_cb(b, hold, LV_EVENT_LONG_PRESSED, NULL);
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
        if (glass_on()) lv_obj_set_style_text_color(n, glass_glow(MINT, 0), 0);
        ink(text_at(o, FONT_BODY, C_TEXT, 22, 131, tr("phút")));
    }
}

static void info_tile(pin_t p, int k, uint32_t bg, uint32_t ink_color, lv_event_cb_t cb)
{
    lv_obj_t *o = tile(k, 2, 1, bg, ink_color, cb, 0);
    square(o, PIN[p].icon, tr(PIN[p].name));
    line[p] = text_line(o, 28, 57);
    lv_obj_set_x(line[p], 92);
    lv_obj_set_width(line[p], 220);
}

static void music_tile(int k)
{
    if (!music_now()->on) { info_tile(PIN_MUSIC, k, 0xc23a3f, CREAM, open_music); return; }
    lv_obj_t *o = tile(k, 2, 1, 0xc23a3f, CREAM, open_music, 0);
    line[PIN_MUSIC] = text_line(o, 28, 49);
    play_icon = music_button(o, 8, pause_music);
    lv_label_set_text(music_button(o, 102, next_music), icon_utf8("skip-next"));
}

static void gauge_tile(gauge_t *g, int k)
{
    gauge_create(grid, g, 24 + k % 4 * 515 / 3, 22, 157, 662, 28, 46, 68);
    if (glass_on()) glass_tile(g->obj, GLASS_PINS, g->color, false);
    lv_obj_add_event_cb(g->obj, hold_gauge, LV_EVENT_LONG_PRESSED, g);
    lv_obj_add_event_cb(g->obj, hold_gauge, LV_EVENT_LONG_PRESSED_REPEAT, g);
}

static void live_tile(pin_t p, int k)
{
    switch (p) {
    case PIN_VOLUME: gauge_tile(&gauge_volume, k); break;
    case PIN_BRIGHT: gauge_tile(&gauge_bright, k); break;
    case PIN_TIMER: timer_tiles(k, built & 6, built & 4); break;
    case PIN_WAKE: square(wake_tile = tile(k, 1, 1, OFF, CREAM, toggle_wake, 0), PIN[p].icon, tr(PIN[p].name)); break;
    case PIN_QUIET: square(quiet_tile = tile(k, 1, 1, OFF, CREAM, toggle_quiet, 0), PIN[p].icon, tr(PIN[p].name)); break;
    case PIN_REST: square(tile(k, 1, 1, OFF, CREAM, rest, 0), PIN[p].icon, tr("Nghỉ")); break;
    case PIN_MUSIC: music_tile(k); break;
    case PIN_WEATHER: info_tile(p, k, PIN[p].color, DARK, open_weather); break;
    case PIN_REMINDER: info_tile(p, k, PIN[p].color, DARK, open_reminder); break;
    default: square(tile(k, 1, 1, PIN[p].color, DARK, p == PIN_CALENDAR ? open_calendar : p == PIN_EXPLORE ? open_explore : open_system, 0), PIN[p].icon, tr(PIN[p].name));
    }
}

static void edit_tile(pin_t p, int k)
{
    const pin_info_t *t = &PIN[p];
    lv_obj_t *o = tile(k, t->w, t->h, t->color, DARK, drop, p);
    ink(lbl(o, icon_font(52), C_TEXT, 20, 14, icon_utf8(t->icon)));
    ink(text_at(o, FONT_BODY, C_TEXT, 22, t->h * 140 - 36, tr(t->name)));
    lv_obj_t *badge = box(o, 44, 44, lv_color_hex(DARK));
    lv_obj_set_style_radius(badge, 22, 0);
    lv_obj_align(badge, LV_ALIGN_TOP_RIGHT, -12, 12);
    lv_obj_remove_flag(badge, LV_OBJ_FLAG_CLICKABLE);
    lv_obj_t *minus = box(badge, 20, 4, lv_color_hex(CREAM));
    lv_obj_set_style_radius(minus, 2, 0);
    lv_obj_center(minus);
    lv_obj_remove_flag(minus, LV_OBJ_FLAG_CLICKABLE);
}

static void plus_tile(int k)
{
    lv_obj_t *o = tile(k, 1, 1, DARK, CREAM, pick, k);
    lv_obj_set_style_bg_opa(o, 90, 0);
    lv_obj_set_style_border_width(o, 3, 0);
    lv_obj_set_style_border_color(o, lv_color_hex(CREAM), 0);
    lv_obj_set_style_border_opa(o, 90, 0);
    lv_obj_t *i = ink(lbl(o, icon_font(56), C_TEXT, 0, 0, icon_utf8("plus")));
    lv_obj_set_style_text_opa(i, 190, 0);
    lv_obj_center(i);
}

static void button(int x, int w, uint32_t bg, uint32_t color, const char *text, lv_event_cb_t cb)
{
    lv_obj_t *b = box(grid, w, 84, lv_color_hex(bg));
    lv_obj_set_pos(b, x, 28);
    lv_obj_set_style_radius(b, 30, 0);
    lv_obj_set_style_opa(b, LV_OPA_70, LV_STATE_PRESSED);
    lv_obj_add_event_cb(b, cb, LV_EVENT_CLICKED, NULL);
    lv_obj_center(lbl(b, FONT_TITLE, lv_color_hex(color), 0, 0, text));
}

static void header(void)
{
    lv_obj_t *t;
    button(546, 150, 0xffc15a, DARK, tr("Xong"), finish);
    if (gone < 0) {
        t = text_at(grid, fonts_make(60), lv_color_hex(CREAM), 40, 91, tr("Sửa ghim"));
        lv_obj_set_style_text_letter_space(t, -2, 0);
        return;
    }
    t = text_at(grid, FONT_TITLE, lv_color_hex(CREAM), 40, 80, "");
    lv_label_set_text_fmt(t, tr("Đã bỏ %s"), tr(PIN[gone].name));
    button(336, 196, OFF, CREAM, tr("Hoàn tác"), undo);
}

static void build(void)
{
    lv_obj_clean(grid);
    wake_tile = quiet_tile = count_tile = play_icon = NULL;
    memset(line, 0, sizeof(line));
    lv_obj_set_style_bg_opa(grid, editing ? 190 : 0, 0);
    if (editing) header();
    for (int k = 0; k < 16; k++) if (pin_free(k)) plus_tile(k);
    for (int i = 0; i < PINS; i++) {
        if (pin_at[i] < 0) continue;
        if (editing) edit_tile(i, pin_at[i]);
        else live_tile(i, pin_at[i]);
    }
}

/* Đổi số này thì phải dựng lại: ô được thêm bớt; ngoài lúc sửa thì còn có nhạc, đang đếm giờ (2), còn từ một giờ (4, số dài hơn) */
static int layout(void)
{
    int next = countdown_next();
    return editing ? changes * 8 : changes * 8 + music_now()->on + (next < 0 ? 0 : countdown_left(next) >= 3600 ? 4 : 2);
}

static void light_up(lv_obj_t *o, pin_t p, bool on)
{
    lv_color_t bg = lv_color_hex(on ? PIN[p].color : OFF);
    if (lv_color_eq(bg, lv_obj_get_style_bg_color(o, 0))) return;
    lv_obj_set_style_bg_color(o, bg, 0);
    lv_obj_set_style_text_color(o, lv_color_hex(on ? DARK : CREAM), 0);
    if (glass_on()) glass_change(o, on ? PIN[p].color : FROST, on);
}

void pins_update(void)
{
    char text[160];
    if (editing && home_main()) edit(false);  /* đã vuốt sang màn khác */
    if (layout() != built) { built = layout(); build(); }
    if (editing) return;
    int next = countdown_next();
    const reminder_t *r = reminder_next();
    if (pin_at[PIN_VOLUME] >= 0) gauge_update(&gauge_volume);
    if (pin_at[PIN_BRIGHT] >= 0) gauge_update(&gauge_bright);
    if (wake_tile) light_up(wake_tile, PIN_WAKE, voice_wake_enabled());
    if (quiet_tile) light_up(quiet_tile, PIN_QUIET, quiet_on());
    if (count_tile) {
        countdown_text(next, text, sizeof(text));
        if (strcmp(text, lv_label_get_text(count_lbl))) { lv_label_set_text(count_lbl, text); lv_obj_invalidate(count_tile); }
        countdown_name(next, text, sizeof(text));
        set_text(count_name, text);
    }
    set_text(line[PIN_MUSIC], music_now()->on ? music_now()->title : tr("Chưa phát"));
    set_text(play_icon, icon_utf8(music_now()->paused ? "play" : "pause"));
    if (home_data.weather.on) lv_snprintf(text, sizeof(text), "%d° %s", home_data.weather.temp, home_data.weather.text);
    else lv_strlcpy(text, forecast_place(text, sizeof(text)) ? tr("Chưa có số") : tr("Chọn nơi"), sizeof(text));
    set_text(line[PIN_WEATHER], text);
    if (r) {
        char when[24], day[16];
        reminder_when(r->at, time(NULL), when, sizeof(when));
        reminder_day(r->at, time(NULL), day, sizeof(day));
        lv_snprintf(text, sizeof(text), "%s %s", when, day[0] ? "" : r->text);   /* có thêm ngày thì hết chỗ cho nội dung */
    } else lv_strcpy(text, tr("Chưa có"));
    set_text(line[PIN_REMINDER], text);
}

void pins_create(lv_obj_t *page)
{
    grid = lv_obj_create(page);
    lv_obj_remove_style_all(grid);
    lv_obj_set_size(grid, 720, 720);
    lv_obj_remove_flag(grid, LV_OBJ_FLAG_SCROLLABLE);
    lv_obj_set_style_bg_color(grid, lv_color_hex(DARK), 0);
    lv_obj_add_event_cb(grid, hold, LV_EVENT_LONG_PRESSED, NULL);
    lv_obj_add_event_cb(grid, blank, LV_EVENT_CLICKED, NULL);
    pin_load();
    built = -1;
    pins_update();
}
