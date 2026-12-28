/* Màn cài đặt nhanh (chi tiết ở system_screen.c): hai cột mức (gauge.c) và năm ô. Thiết kế: docs/giao-dien.md */
#include "forecast.h"
#include "gauge.h"
#include "lang.h"
#include "lang_switch.h"
#include "quiet.h"
#include "reminder.h"
#include "screens.h"
#include "voice.h"
#include "wake_word.h"
#include "widgets.h"
#include "wifi.h"
#include <string.h>

#define DARK 0x1a1530
#define CREAM 0xfff3e2
#define BLUE 0x8fd3ff

static lv_obj_t *wifi_tile, *wake_tile, *quiet_tile, *place_tile, *mic_btn;
static lv_timer_t *timer;
static bool no_clock;                         /* vừa bật không làm phiền mà panel chưa có giờ */

/* ---- năm ô bên phải ---- */

static lv_obj_t *tile(lv_obj_t *root, int y, const char *icon, const char *name, lv_event_cb_t cb)
{
    lv_obj_t *o = box(root, 220, 107, lv_color_hex(0x30294f));
    lv_obj_set_style_radius(o, 28, 0);
    lv_obj_set_pos(o, 476, y);
    lv_obj_set_style_text_color(o, lv_color_hex(CREAM), 0);
    lv_obj_set_style_opa(o, LV_OPA_70, LV_STATE_PRESSED);
    lv_obj_add_event_cb(o, cb, LV_EVENT_CLICKED, NULL);
    ink(lbl(o, icon_font(30), C_TEXT, 20, 9, icon_utf8(icon)));
    squeeze(ink(text_at(o, FONT_SMALL, C_TEXT, 22, 62, name)), 184);
    lv_obj_t *v = ink(text_at(o, FONT_BODY, C_TEXT, 22, 93, ""));
    lv_label_set_long_mode(v, LV_LABEL_LONG_DOT);
    lv_obj_set_size(v, 180, FONT_BODY->line_height);
    return o;
}

/* color: màu khi đang bật, 0 = tắt */
static void tile_update(lv_obj_t *o, uint32_t color, const char *value)
{
    lv_obj_t *v = lv_obj_get_child(o, 2);
    if (strcmp(lv_label_get_text(v), value)) {
        lv_label_set_text(v, value);
        use_font(v, FONT_BODY);
        squeeze(v, 180);
    }
    lv_color_t bg = lv_color_hex(color ? color : 0x30294f);
    if (lv_color_eq(lv_obj_get_style_bg_color(o, 0), bg)) return;
    lv_obj_set_style_bg_color(o, bg, 0);
    lv_obj_set_style_text_color(o, lv_color_hex(color ? DARK : CREAM), 0);
}

static void tick(lv_timer_t *t)
{
    (void)t;
    char text[WIFI_SSID_MAX], clock[8];
    gauge_update(&gauge_volume);                  /* mức có thể đổi bằng giọng nói */
    gauge_update(&gauge_bright);
    bool wifi = wifi_link(text, sizeof(text), NULL);
    tile_update(wifi_tile, wifi ? BLUE : 0, wifi ? text : tr("Chưa kết nối"));
    tile_update(wake_tile, voice_wake_enabled() ? BLUE : 0, "\"" WAKE_WORD "\"");
    time_t now = time(NULL);
    bool quiet = quiet_at(now);
    if (quiet) {
        reminder_clock(quiet_end(now), clock, sizeof(clock));
        lv_snprintf(text, sizeof(text), tr("Đến %s"), clock);
    }
    tile_update(quiet_tile, quiet ? 0xa78bff : 0, quiet ? text : no_clock ? tr("Chưa có giờ") : tr("Tắt"));
    tile_update(place_tile, 0, forecast_place(text, sizeof(text)) ? text : tr("Chưa chọn"));
    wake_mic_update(mic_btn);
}

static void back(lv_event_t *e) { (void)e; screen_open(&screen_home); }
static void open_wifi(lv_event_t *e) { (void)e; screen_open(&screen_wifi); }
static void open_system(lv_event_t *e) { (void)e; system_open(); }
static void open_place(lv_event_t *e) { (void)e; place_open(&screen_settings); }
static void toggle_wake(lv_event_t *e) { (void)e; voice_set_wake(!voice_wake_enabled()); tick(NULL); }
static void toggle_quiet(lv_event_t *e) { (void)e; no_clock = !quiet_set(!quiet_on(), 0, time(NULL)); tick(NULL); }

static void create(lv_obj_t *root)
{
    lv_obj_t *page = box(root, 720, 720, lv_color_hex(DARK));
    lv_obj_set_style_radius(page, 0, 0);
    lv_obj_set_style_text_color(page, lv_color_hex(CREAM), 0);
    header_btn(page, 8, 8, "chevron-left", back);
    ink(text_at(page, fonts_make(34), C_TEXT, 92, 63, tr("Cài đặt")));
    mic_btn = wake_mic(page, 448);
    lv_obj_set_y(mic_btn, 8);
    lang_switch(page, 544, 21);
    gauge_create(page, &gauge_volume, 24, 104, 206, 592, 36, 52, 77);
    gauge_create(page, &gauge_bright, 250, 104, 206, 592, 36, 52, 77);
    wifi_tile = tile(page, 104, "wifi", "Wi-Fi", open_wifi);
    wake_tile = tile(page, 225, "microphone", tr("Gọi bằng"), toggle_wake);
    quiet_tile = tile(page, 346, "moon-waning-crescent", tr("Không làm phiền"), toggle_quiet);
    place_tile = tile(page, 467, "map-marker", tr("Nơi ở"), open_place);
    tile_update(tile(page, 589, "cog", tr("Hệ thống"), open_system), 0, tr("Tất cả cài đặt"));
    no_clock = false;
    tick(NULL);
    timer = lv_timer_create(tick, 200, NULL);
}

static void destroy(void) { lv_timer_delete(timer); }

const screen_t screen_settings = { .create = create, .destroy = destroy };
