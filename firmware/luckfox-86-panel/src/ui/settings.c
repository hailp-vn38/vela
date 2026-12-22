/* Màn cài đặt: hai cột mức (gauge.c) và bốn ô. Thiết kế: docs/giao-dien.md */
#include "device.h"
#include "forecast.h"
#include "gauge.h"
#include "screens.h"
#include "sysinfo.h"
#include "voice.h"
#include "wake_word.h"
#include "widgets.h"
#include <string.h>

#define DARK 0x1a1530
#define CREAM 0xfff3e2

static lv_obj_t *wifi_tile, *wake_tile, *server_tile, *place_tile, *mic_btn;
static lv_timer_t *timer;

/* ---- bốn ô bên phải ---- */

static lv_obj_t *tile(lv_obj_t *root, int y, const char *icon, const char *name, lv_event_cb_t cb)
{
    lv_obj_t *o = box(root, 220, 136, lv_color_hex(0x30294f));
    lv_obj_set_style_radius(o, 32, 0);
    lv_obj_set_pos(o, 476, y);
    lv_obj_set_style_text_color(o, lv_color_hex(CREAM), 0);
    lv_obj_set_style_opa(o, LV_OPA_70, LV_STATE_PRESSED);
    lv_obj_add_event_cb(o, cb, LV_EVENT_CLICKED, NULL);
    ink(lbl(o, icon_font(36), C_TEXT, 20, 14, icon_utf8(icon)));
    ink(text_at(o, FONT_BODY, C_TEXT, 22, 83, name));
    lv_obj_t *v = ink(text_at(o, FONT_BODY, C_TEXT, 22, 113, ""));
    lv_label_set_long_mode(v, LV_LABEL_LONG_DOT);
    lv_obj_set_size(v, 180, FONT_BODY->line_height);
    return o;
}

static void tile_update(lv_obj_t *o, bool on, const char *value)
{
    lv_obj_t *v = lv_obj_get_child(o, 2);
    if (strcmp(lv_label_get_text(v), value)) lv_label_set_text(v, value);
    lv_color_t bg = lv_color_hex(on ? 0x8fd3ff : 0x30294f);
    if (lv_color_eq(lv_obj_get_style_bg_color(o, 0), bg)) return;
    lv_obj_set_style_bg_color(o, bg, 0);
    lv_obj_set_style_text_color(o, lv_color_hex(on ? DARK : CREAM), 0);
}

static void tick(lv_timer_t *t)
{
    (void)t;
    char text[SERVER_MAX];
    gauge_update(&gauge_volume);                  /* mức có thể đổi bằng giọng nói */
    gauge_update(&gauge_bright);
    bool wifi = sysinfo_wifi_link(text, sizeof(text), NULL, NULL);
    tile_update(wifi_tile, wifi, wifi ? text : "Chưa kết nối");
    tile_update(wake_tile, voice_wake_enabled(), "\"" WAKE_WORD "\"");
    server_address(text, sizeof(text));
    tile_update(server_tile, false, text[0] ? text : "Chưa đặt");
    tile_update(place_tile, false, forecast_place(text, sizeof(text)) ? text : "Chưa chọn");
    wake_mic_update(mic_btn);
}

static void back(lv_event_t *e) { (void)e; screen_open(&screen_home); }
static void open_wifi(lv_event_t *e) { (void)e; screen_open(&screen_wifi); }
static void open_server(lv_event_t *e) { (void)e; screen_open(&screen_server); }
static void open_place(lv_event_t *e) { (void)e; place_open(&screen_settings); }
static void toggle_wake(lv_event_t *e) { (void)e; voice_set_wake(!voice_wake_enabled()); tick(NULL); }

static void create(lv_obj_t *root)
{
    lv_obj_t *page = box(root, 720, 720, lv_color_hex(DARK));
    lv_obj_set_style_radius(page, 0, 0);
    lv_obj_set_style_text_color(page, lv_color_hex(CREAM), 0);
    header_btn(page, 8, 8, "chevron-left", back);
    ink(text_at(page, fonts_make(34), C_TEXT, 92, 63, "Cài đặt"));
    mic_btn = wake_mic(page, 624);
    gauge_create(page, &gauge_volume, 24, 104, 206, 592, 36, 52, 77);
    gauge_create(page, &gauge_bright, 250, 104, 206, 592, 36, 52, 77);
    wifi_tile = tile(page, 104, "wifi", "Wi-Fi", open_wifi);
    wake_tile = tile(page, 256, "microphone", "Gọi bằng", toggle_wake);
    server_tile = tile(page, 408, "server", "Server", open_server);
    place_tile = tile(page, 560, "map-marker", "Nơi ở", open_place);
    tick(NULL);
    timer = lv_timer_create(tick, 200, NULL);
}

static void destroy(void) { lv_timer_delete(timer); }

const screen_t screen_settings = { .create = create, .destroy = destroy };
