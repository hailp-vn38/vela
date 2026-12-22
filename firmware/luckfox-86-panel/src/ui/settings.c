/* Màn cài đặt: hai cột mức (kéo hoặc chạm để đổi) và ba ô. Thiết kế: docs/giao-dien.md.
 * Kéo thì đổi ngay; thả tay mới ghi file (tránh ghi eMMC liên tục) */
#include "backlight.h"
#include "device.h"
#include "screens.h"
#include "speaker.h"
#include "sysinfo.h"
#include "voice.h"
#include "wake_word.h"
#include "widgets.h"
#include <string.h>

#define GAUGE_H 592
#define DARK 0x1a1530
#define CREAM 0xfff3e2

typedef struct {
    int (*get)(void);
    void (*set)(int v, bool save);
    int min;
    uint32_t color;
    lv_obj_t *obj, *value, *icon;
    int shown;
} gauge_t;

static gauge_t volume = { .get = speaker_volume, .set = speaker_set_volume, .color = 0x8fd3ff };
static gauge_t bright = { .get = backlight_get, .set = backlight_set, .min = BACKLIGHT_MIN, .color = 0xffc15a };
static lv_obj_t *wifi_tile, *wake_tile, *server_tile, *mic_btn;
static lv_timer_t *timer;

/* ---- cột mức ---- */

static void gauge_draw(lv_event_t *e)
{
    gauge_t *g = lv_event_get_user_data(e);
    lv_area_t part;
    lv_obj_get_coords(g->obj, &part);
    part.y1 = part.y2 + 1 - GAUGE_H * g->shown / 100;
    draw_part(e, lv_color_hex(g->color), 36, &part);
}

static void gauge_update(gauge_t *g)
{
    int v = g->get();
    if (v == g->shown) return;
    g->shown = v;
    lv_label_set_text_fmt(g->value, "%d%%", v);
    lv_obj_set_style_text_color(g->value, v > 86 ? lv_color_hex(DARK) : lv_color_white(), 0);      /* mức đã ngập tới chữ */
    lv_obj_set_style_text_color(g->icon, lv_color_hex(v < 10 ? CREAM : DARK), 0);
    lv_obj_invalidate(g->obj);
}

static void gauge_touch(lv_event_t *e)
{
    gauge_t *g = lv_event_get_user_data(e);
    lv_point_t p;
    lv_area_t a;
    lv_indev_get_point(lv_indev_active(), &p);
    lv_obj_get_coords(g->obj, &a);
    int v = (a.y2 - p.y) * 100 / GAUGE_H;
    g->set(LV_CLAMP(g->min, v, 100), lv_event_get_code(e) != LV_EVENT_PRESSING);
    gauge_update(g);
}

static void gauge_create(lv_obj_t *root, gauge_t *g, int x, const char *icon)
{
    g->obj = box(root, 206, GAUGE_H, lv_color_hex(0x30294f));
    lv_obj_set_style_radius(g->obj, 36, 0);
    lv_obj_set_pos(g->obj, x, 104);
    lv_obj_add_event_cb(g->obj, gauge_draw, LV_EVENT_DRAW_MAIN_END, g);
    lv_obj_add_event_cb(g->obj, gauge_touch, LV_EVENT_PRESSING, g);
    lv_obj_add_event_cb(g->obj, gauge_touch, LV_EVENT_RELEASED, g);
    lv_obj_add_event_cb(g->obj, gauge_touch, LV_EVENT_PRESS_LOST, g);
    lv_font_t *f = fonts_make(52);
    g->value = text_at(g->obj, f, lv_color_white(), 0, 77, "");
    lv_obj_set_width(g->value, 206);
    lv_obj_set_style_text_align(g->value, LV_TEXT_ALIGN_CENTER, 0);
    g->icon = lbl(g->obj, icon_font(56), lv_color_hex(DARK), 0, 0, icon_utf8(icon));
    lv_obj_align(g->icon, LV_ALIGN_BOTTOM_MID, 0, -30);
    g->shown = -1;
    gauge_update(g);
}

/* ---- ba ô bên phải ---- */

static lv_obj_t *tile(lv_obj_t *root, int y, const char *icon, const char *name, lv_event_cb_t cb)
{
    lv_obj_t *o = box(root, 220, 187, lv_color_hex(0x30294f));
    lv_obj_set_style_radius(o, 32, 0);
    lv_obj_set_pos(o, 476, y);
    lv_obj_set_style_text_color(o, lv_color_hex(CREAM), 0);
    lv_obj_set_style_opa(o, LV_OPA_70, LV_STATE_PRESSED);
    lv_obj_add_event_cb(o, cb, LV_EVENT_CLICKED, NULL);
    ink(lbl(o, icon_font(44), C_TEXT, 22, 20, icon_utf8(icon)));
    ink(text_at(o, FONT_BODY, C_TEXT, 22, 99, name));
    lv_obj_t *v = ink(text_at(o, FONT_BODY, C_TEXT, 22, 129, ""));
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
    gauge_update(&volume);                    /* mức có thể đổi bằng giọng nói */
    gauge_update(&bright);
    bool wifi = sysinfo_wifi_link(text, sizeof(text), NULL, NULL);
    tile_update(wifi_tile, wifi, wifi ? text : "Chưa kết nối");
    tile_update(wake_tile, voice_wake_enabled(), "\"" WAKE_WORD "\"");
    server_address(text, sizeof(text));
    tile_update(server_tile, false, text[0] ? text : "Chưa đặt");
    wake_mic_update(mic_btn);
}

static void back(lv_event_t *e) { (void)e; screen_open(&screen_home); }
static void open_wifi(lv_event_t *e) { (void)e; screen_open(&screen_wifi); }
static void open_server(lv_event_t *e) { (void)e; screen_open(&screen_server); }
static void toggle_wake(lv_event_t *e) { (void)e; voice_set_wake(!voice_wake_enabled()); tick(NULL); }

static void create(lv_obj_t *root)
{
    lv_obj_t *page = box(root, 720, 720, lv_color_hex(DARK));
    lv_obj_set_style_radius(page, 0, 0);
    lv_obj_set_style_text_color(page, lv_color_hex(CREAM), 0);
    header_btn(page, 8, 8, "chevron-left", back);
    ink(text_at(page, fonts_make(34), C_TEXT, 92, 63, "Cài đặt"));
    mic_btn = wake_mic(page, 624);
    gauge_create(page, &volume, 24, "volume-high");
    gauge_create(page, &bright, 250, "brightness-6");
    wifi_tile = tile(page, 104, "wifi", "Wi-Fi", open_wifi);
    wake_tile = tile(page, 306, "microphone", "Gọi bằng", toggle_wake);
    server_tile = tile(page, 509, "server", "Server", open_server);
    tick(NULL);
    timer = lv_timer_create(tick, 200, NULL);
}

static void destroy(void) { lv_timer_delete(timer); }

const screen_t screen_settings = { .create = create, .destroy = destroy };
