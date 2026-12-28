/* Màn hệ thống: mỗi nhóm cài đặt là một tầng nước, chạm thì tầng đó nở ra.
 * Dựng lại cả màn khi có gì đổi (view_t), trừ lúc ngón tay còn trên màn. Mẫu: docs/giao-dien/he-thong.html */
#include "apps.h"
#include "backlight.h"
#include "chime.h"
#include "device.h"
#include "forecast.h"
#include "gestures.h"
#include "lang.h"
#include "lang_switch.h"
#include "power.h"
#include "quiet.h"
#include "scene.h"
#include "screens.h"
#include "speakers.h"
#include "stage.h"
#include "sysinfo.h"
#include "update.h"
#include "updater.h"
#include "voice.h"
#include "wake_word.h"
#include "web.h"
#include "web_panel.h"
#include "widgets.h"
#include "wifi.h"
#include <stdio.h>
#include <string.h>
#include <time.h>

#define DARK 0x1a1530
#define CREAM 0xfff3e2
#define TOP 112                               /* mặt nước đầu tiên */
#define THIN 49                               /* tầng thu mỏng */
#define TIERS 6
#define BOAT 84
#define SUN_X 560
#define HOLD_MS 3000

enum { NET, VOICE, SCREEN, GESTURE, PLACE, DEVICE, NONE = -1 };

typedef struct { const char *name, *icon; uint32_t water, tile, ink; } tier_t;
static const tier_t TIER[TIERS] = {
    { "Mạng", "wifi", 0x8fd3ff, 0x6fbdf0, DARK },
    { "Trợ lý", "microphone", 0x5fb0e6, 0x4398d1, DARK },
    { "Màn hình", "brightness-6", 0x2b70ab, 0x1f5a8f, CREAM },
    { "Cử chỉ 2 ngón", "tablet", 0x235f96, 0x1a4d7d, CREAM },
    { "Nơi ở và giờ", "map-marker", 0x1b4d80, 0x143d69, CREAM },
    { "Thiết bị", "information-outline", 0x102f55, 0x1c4270, CREAM },
};

/* Mọi thứ đang hiện. Khác lần dựng trước thì dựng lại. Ngoài các dòng tóm tắt, chỉ điền phần của tầng đang mở */
typedef struct {
    int tier, idle, dbm, mem;
    int gesture[SWIPES], picking;
    bool wifi, wake, chime, nightly;
    int speaker;                              /* loa Bluetooth đang dùng, -1: không có */
    voice_link_t link;
    power_state_t power;
    update_state_t update;
    int update_pct;
    bool update_wait;                         /* có bản mới nhưng đang có việc dở */
    char ssid[WIFI_SSID_MAX], web[40], server[SERVER_MAX], place[64], clock[40], zone[16], uptime[32];
} view_t;

/* Ô có phần tô chạy từ trái sang; chữ và hình nằm trong phần tô thì đổi sang màu tối */
typedef struct {
    lv_obj_t *obj, *fill, *text[2];           /* text: dòng chữ đổi được, bản sáng và bản tối */
    uint32_t color;
} meter_t;

extern const unsigned char timer_boat_data[], setup_sail2_data[];
extern const size_t timer_boat_size, setup_sail2_size;

static lv_obj_t *root_obj, *page, *mic_btn;
static lv_timer_t *timer;
static lv_draw_buf_t *boat;
static view_t shown;
static int tier = NONE;
static int picking = SWIPE_NONE;              /* đang chọn ứng dụng cho hướng này */
static meter_t light[2], hold[2];
static uint32_t held_at;
static bool erasing;                          /* lần khởi động lại gần nhất có kèm xóa cài đặt */

/* ---- dữ liệu ---- */

static void idle_name(int s, char *out, size_t cap)
{
    if (!s) snprintf(out, cap, tr("Không"));
    else snprintf(out, cap, s < 60 ? tr("%d giây") : tr("%d phút"), s < 60 ? s : s / 60);
}

static void read_clock(view_t *v)
{
    static const char *const DAY[] = { "chủ nhật", "thứ hai", "thứ ba", "thứ tư", "thứ năm", "thứ sáu", "thứ bảy" };
    time_t t = time(NULL);
    struct tm tm;
    localtime_r(&t, &tm);
    if (tm.tm_year + 1900 < 2024) snprintf(v->clock, sizeof(v->clock), tr("Chưa có giờ"));        /* chưa có giờ NTP/RTC */
    else snprintf(v->clock, sizeof(v->clock), "%02d:%02d, %s %d/%d", tm.tm_hour, tm.tm_min, tr(DAY[tm.tm_wday]), tm.tm_mday, tm.tm_mon + 1);
    int min = (int)(tm.tm_gmtoff / 60), rest = LV_ABS(min) % 60;
    snprintf(v->zone, sizeof(v->zone), rest ? "GMT%c%d:%02d" : "GMT%c%d", min < 0 ? '-' : '+', LV_ABS(min) / 60, rest);
}

static void read_view(view_t *v)
{
    wifi_status_t st;
    memset(v, 0, sizeof(*v));                 /* so bằng memcmp nên phần thừa sau chuỗi cũng phải bằng 0 */
    v->tier = tier;
    v->picking = picking;
    for (int i = 0; i < SWIPES; i++) v->gesture[i] = gesture_app(i);
    v->idle = screensaver_idle();
    v->wake = voice_wake_enabled();
    v->power = power_state();
    wifi_get(NULL, 0, &st, NULL, NULL, 0);
    v->wifi = st.connected;
    v->speaker = speakers()->on;
    if (v->wifi) snprintf(v->ssid, sizeof(v->ssid), "%s", st.ssid);
    forecast_place(v->place, sizeof(v->place));
    if (tier == NET) {
        if (v->wifi) v->dbm = st.signal;
        if (!web_enabled()) snprintf(v->web, sizeof(v->web), tr("Đang tắt"));
        else if (!web_address(v->web, sizeof(v->web))) snprintf(v->web, sizeof(v->web), web_state() == WEB_FAILED ? tr("Không mở được") : tr("Đang chờ mạng"));
    } else if (tier == VOICE) {
        v->chime = chime_enabled();
        v->link = voice_link(NULL, 0);
        server_address(v->server, sizeof(v->server));
    } else if (tier == PLACE) {
        read_clock(v);
        v->nightly = quiet_nightly();
    } else if (tier == DEVICE) {
        int s = sysinfo_uptime();
        v->mem = sysinfo_free_mb();
        v->update = update_state(&v->update_pct);
        v->update_wait = v->update == UPDATE_READY && !updater_free();
        if (s < 3600) snprintf(v->uptime, sizeof(v->uptime), tr("%d phút"), s / 60);
        else if (s < 86400) snprintf(v->uptime, sizeof(v->uptime), tr("%d giờ"), s / 3600);
        else snprintf(v->uptime, sizeof(v->uptime), tr_n("%d ngày", s / 86400), s / 86400);
    }
}

/* ---- mặt nước ---- */

static int top_of(int i)
{
    if (tier == NONE) return TOP + (720 - TOP) * i / TIERS;
    return i <= tier ? TOP + THIN * i : 720 - THIN * (TIERS - i);
}

static void rect(lv_layer_t *l, int x1, int y1, int x2, int y2, int radius, uint32_t color)
{
    lv_draw_rect_dsc_t d;
    lv_draw_rect_dsc_init(&d);
    d.bg_color = lv_color_hex(color);
    d.radius = radius;
    lv_area_t a = { x1, y1, x2, y2 };
    lv_draw_rect(l, &d, &a);
}

static void draw(lv_event_t *e)
{
    static const struct { int r; uint32_t color; } SUN[] = { { 170, 0x5b3279 }, { 104, 0x8b3c7d }, { 50, 0xff8d5c } };
    lv_layer_t *l = lv_event_get_layer(e);
    lv_draw_image_dsc_t d;
    if (l->_clip_area.y1 <= TOP) {
        rect(l, 0, 0, 719, TOP + 2, 0, 0x38296b);
        for (int i = 0; i < 3; i++) rect(l, SUN_X - SUN[i].r, TOP - SUN[i].r, SUN_X + SUN[i].r - 1, TOP + SUN[i].r - 1, LV_RADIUS_CIRCLE, SUN[i].color);
        if (boat) {
            lv_draw_image_dsc_init(&d);
            d.src = boat;
            d.scale_x = d.scale_y = LV_SCALE_NONE * BOAT / boat->header.w;
            lv_area_t a = { 392, TOP - 74, 392 + boat->header.w - 1, TOP - 74 + boat->header.h - 1 };
            lv_draw_image(l, &d, &a);
        }
    }
    lv_draw_image_dsc_init(&d);
    d.src = wave_strip();
    d.recolor_opa = LV_OPA_COVER;
    for (int i = 0; i < TIERS; i++) {
        int y = top_of(i), x = -30 * (i % 2);                        /* hai tầng kề nhau lệch nửa bước sóng */
        rect(l, 0, y + WAVE_H / 2, 719, i + 1 < TIERS ? top_of(i + 1) + WAVE_H / 2 - 1 : 719, 0, TIER[i].water);
        d.recolor = lv_color_hex(TIER[i].water);
        lv_area_t a = { x, y - WAVE_H / 2, x + WAVE_W - 1, y + WAVE_H / 2 - 1 };
        lv_draw_image(l, &d, &a);
    }
}

/* ---- mảnh dựng ---- */

static lv_obj_t *word(lv_obj_t *p, int px, int x, int baseline, const char *t)
{
    return ink(text_at(p, px == 30 ? FONT_TITLE : px == 24 ? FONT_BODY : fonts_make(px), C_TEXT, x, baseline, t));
}

/* Dòng chữ phụ cỡ 22, nhạt hơn */
static lv_obj_t *note(lv_obj_t *p, int x, int baseline, const char *t)
{
    lv_obj_t *l = word(p, 22, x, baseline, t);
    lv_obj_set_style_text_opa(l, 210, 0);
    return l;
}

static lv_obj_t *sign(lv_obj_t *p, int px, int x, int y, const char *icon) { return ink(lbl(p, icon_font(px), C_TEXT, x, y, icon_utf8(icon))); }

static void clip_to(lv_obj_t *l, int w)
{
    lv_label_set_long_mode(l, LV_LABEL_LONG_DOT);
    lv_obj_set_size(l, w, lv_obj_get_style_text_font(l, 0)->line_height);
    squeeze(l, w);
}

static lv_obj_t *tile(int x, int y, int w, int h, uint32_t bg, uint32_t color, lv_event_cb_t cb, int arg)
{
    lv_obj_t *o = stage_button(page, x, y, w, h, lv_color_hex(bg), NULL);
    lv_obj_set_style_radius(o, 28, 0);
    lv_obj_set_style_text_color(o, lv_color_hex(color), 0);
    lv_obj_add_event_cb(o, cb, LV_EVENT_CLICKED, (void *)(intptr_t)arg);
    return o;
}

static void fact(int x, int y, int w, const char *name, const char *value)
{
    squeeze(note(page, x, y + 22, name), w);
    squeeze(word(page, 30, x, y + 58, value), w);
}

/* Ô rộng mở một màn khác */
static void link_tile(int y, const char *icon, const char *name, const char *value, lv_event_cb_t cb)
{
    lv_obj_t *o = tile(24, y, 672, 128, TIER[tier].tile, TIER[tier].ink, cb, 0);
    sign(o, 64, 24, 32, icon);
    squeeze(note(o, 116, 71, name), 470);
    clip_to(word(o, 30, 116, 105, value), 470);
    sign(o, 44, 604, 42, "chevron-right");
}

static void switch_tile(int x, int y, bool on, const char *icon, const char *name, lv_event_cb_t cb)
{
    lv_obj_t *o = tile(x, y, 329, 138, on ? CREAM : TIER[tier].tile, on ? DARK : TIER[tier].ink, cb, 0);
    sign(o, 38, 20, 13, icon);
    squeeze(note(o, 22, 81, name), 290);
    word(o, 30, 22, 115, on ? tr("Bật") : tr("Tắt"));
}

static void draw_fill(lv_event_t *e)
{
    meter_t *m = lv_event_get_user_data(e);
    lv_area_t a;
    lv_obj_get_coords(m->obj, &a);            /* vẽ cả ô, phần thừa bị cắt theo mép của fill */
    rect(lv_event_get_layer(e), a.x1, a.y1, a.x2, a.y2, 28, m->color);
}

/* content dựng cùng một nội dung hai lần: lên ô và lên phần tô; trả về dòng chữ đổi được */
static void meter(meter_t *m, int x, int y, int h, uint32_t bg, uint32_t color, lv_event_cb_t cb, int i, lv_obj_t *(*content)(lv_obj_t *p, int i))
{
    m->color = color;
    m->obj = tile(x, y, 329, h, bg, CREAM, NULL, 0);
    lv_obj_set_style_opa(m->obj, LV_OPA_COVER, LV_STATE_PRESSED);
    lv_obj_add_event_cb(m->obj, cb, LV_EVENT_ALL, (void *)(intptr_t)i);
    m->text[0] = content(m->obj, i);
    m->fill = box(m->obj, 0, h, lv_color_black());
    lv_obj_set_style_bg_opa(m->fill, 0, 0);
    lv_obj_set_style_radius(m->fill, 0, 0);
    lv_obj_set_style_text_color(m->fill, lv_color_hex(DARK), 0);
    lv_obj_remove_flag(m->fill, LV_OBJ_FLAG_CLICKABLE);
    lv_obj_add_event_cb(m->fill, draw_fill, LV_EVENT_DRAW_MAIN, m);
    m->text[1] = content(m->fill, i);
}

static void meter_set(meter_t *m, int pct, const char *text)
{
    lv_obj_set_width(m->fill, 329 * pct / 100);
    for (int k = 0; k < 2; k++) set_text(m->text[k], text);
}

/* ---- thao tác ---- */

static void refresh(void) { lv_timer_ready(timer); }                 /* dựng lại sau khi sự kiện này xong */
static void back(lv_event_t *e)
{
    (void)e;
    if (tier == NONE) { screen_back(); return; }
    if (picking != SWIPE_NONE) picking = SWIPE_NONE;
    else tier = NONE;
    refresh();
}
static void pick_tier(lv_event_t *e) { int i = (int)(intptr_t)lv_event_get_user_data(e); tier = i == tier ? NONE : i; picking = SWIPE_NONE; refresh(); }
static void open_wifi(lv_event_t *e) { (void)e; screen_open(&screen_wifi); }
static void open_web(lv_event_t *e) { (void)e; screen_open(&screen_web); }
static void open_speaker(lv_event_t *e) { (void)e; screen_open(&screen_speaker); }
static void open_server(lv_event_t *e) { (void)e; screen_open(&screen_server); }
static void open_place(lv_event_t *e) { (void)e; place_open(&screen_system); }
static void toggle_wake(lv_event_t *e) { (void)e; voice_set_wake(!voice_wake_enabled()); refresh(); }
static void toggle_chime(lv_event_t *e) { (void)e; chime_set(!chime_enabled()); refresh(); }
static void toggle_nightly(lv_event_t *e) { (void)e; quiet_set_nightly(!quiet_nightly()); refresh(); }
static void tap_update(lv_event_t *e) { (void)e; updater_tap(); refresh(); }
static void pick_size(lv_event_t *e) { text_size_set((text_size_t)(intptr_t)lv_event_get_user_data(e)); screen_reload(); }
static void pick_idle(lv_event_t *e) { screensaver_set_idle((int)(intptr_t)lv_event_get_user_data(e)); refresh(); }

static void pick_swipe(lv_event_t *e) { picking = (int)(intptr_t)lv_obj_get_user_data(lv_event_get_current_target_obj(e)); refresh(); }
static void pick_app(lv_event_t *e) { gesture_set(picking, (int)(intptr_t)lv_event_get_user_data(e)); picking = SWIPE_NONE; refresh(); }

static void show_light(int i)
{
    char t[8];
    snprintf(t, sizeof(t), "%d%%", screensaver_light(i));
    meter_set(&light[i], screensaver_light(i), t);
}

static void slide(lv_event_t *e)
{
    int i = (int)(intptr_t)lv_event_get_user_data(e);
    lv_event_code_t code = lv_event_get_code(e);
    bool done = code == LV_EVENT_RELEASED || code == LV_EVENT_PRESS_LOST;
    if (code != LV_EVENT_PRESSED && code != LV_EVENT_PRESSING && !done) return;
    lv_point_t p;
    lv_area_t a;
    lv_indev_get_point(lv_indev_active(), &p);
    lv_obj_get_coords(light[i].obj, &a);
    int pct = ((p.x - a.x1) * 20 + 164) / 329 * 5;
    screensaver_set_light(i, LV_CLAMP(BACKLIGHT_MIN, pct, 100), done);
    show_light(i);
}

static const char *hold_hint(int i, bool on)
{
    if (on) return i ? tr("Cả Wi-Fi, lời nhắc") : tr("Giữ tiếp");
    return shown.power == POWER_FAILED && i == erasing ? tr("Chưa làm được") : tr("Giữ 3 giây");
}

static void hold_btn(lv_event_t *e)
{
    int i = (int)(intptr_t)lv_event_get_user_data(e);
    lv_event_code_t code = lv_event_get_code(e);
    if (code == LV_EVENT_PRESSED) held_at = lv_tick_get();
    if (code == LV_EVENT_RELEASED || code == LV_EVENT_PRESS_LOST) meter_set(&hold[i], 0, hold_hint(i, false));
    if (code != LV_EVENT_PRESSING) return;
    uint32_t ms = LV_MIN(lv_tick_elaps(held_at), HOLD_MS);
    meter_set(&hold[i], (int)(ms * 100 / HOLD_MS), hold_hint(i, true));
    if (ms < HOLD_MS) return;
    lv_indev_wait_release(lv_indev_active());
    erasing = i;
    power_restart(erasing);
    refresh();
}

/* ---- trong từng tầng; y: dưới tên tầng ---- */

static lv_obj_t *half_tile(int x, int y, const char *icon, const char *name, const char *value, lv_event_cb_t cb)
{
    lv_obj_t *o = tile(x, y, 329, 128, TIER[tier].tile, TIER[tier].ink, cb, 0);
    sign(o, 54, 20, 37, icon);
    squeeze(note(o, 88, 71, name), 225);
    clip_to(word(o, 30, 88, 105, value), 225);
    return o;
}

static void build_net(int y)
{
    const view_t *v = &shown;
    lv_obj_t *web = tile(24, y + 140, v->wifi ? 448 : 672, 124, TIER[NET].tile, DARK, open_web, 0);
    sign(web, 54, 24, 35, "connection");
    squeeze(note(web, 100, 50, tr("Trang web của panel")), 330);
    clip_to(word(web, 26, 100, 89, !strncmp(v->web, "http://", 7) ? v->web + 7 : v->web), 330);
    int bars = v->dbm >= -55 ? 4 : v->dbm >= -65 ? 3 : v->dbm >= -75 ? 2 : 1;
    bool pair = speakers()->ready;            /* có Bluetooth: ô Wi-Fi nhường nửa phải cho ô loa */
    if (pair) half_tile(367, y, "speaker-bluetooth", tr("Loa Bluetooth"), v->speaker < 0 ? tr("Chưa nối") : speaker_at(v->speaker)->name, open_speaker);
    if (!v->wifi && pair) { half_tile(24, y, "wifi-off", tr("Chưa kết nối"), tr("Chọn Wi-Fi"), open_wifi); return; }
    if (!v->wifi) { link_tile(y, "wifi-off", tr("Chưa kết nối"), tr("Chọn Wi-Fi"), open_wifi); return; }
    static const char *const NAME[] = { "Đang nối, sóng yếu", "Đang nối, sóng vừa", "Đang nối, sóng khá", "Đang nối, sóng mạnh" };
    char t[24];
    snprintf(t, sizeof(t), "wifi-strength-%d", bars);
    char name[40];
    snprintf(name, sizeof(name), "Wi-Fi, %s", tr(NAME[bars - 1]) + strlen(tr("Đang nối, ")));
    if (pair) half_tile(24, y, t, name, v->ssid, open_wifi);
    else link_tile(y, t, tr(NAME[bars - 1]), v->ssid, open_wifi);
    snprintf(t, sizeof(t), "%d dBm", v->dbm);
    fact(496, y + 162, 200, tr("Cường độ sóng"), t);
}

static void build_voice(int y)
{
    const view_t *v = &shown;
    const char *state = v->link == LINK_OK ? tr("Server, đã kết nối") : v->link == LINK_UNREACHABLE ? tr("Server, không kết nối được")
                      : v->link == LINK_FAIL ? tr("Server, chưa mở được phiên") : v->link == LINK_CHECKING ? tr("Server, đang kết nối") : "Server";
    lv_obj_t *o = tile(24, y, 672, 106, TIER[VOICE].tile, DARK, open_server, 0);
    sign(o, 52, 24, 27, v->link == LINK_UNREACHABLE ? "server-off" : "server");
    squeeze(note(o, 100, 40, state), 490);
    clip_to(word(o, 30, 100, 76, v->server[0] ? v->server : tr("Chưa đặt địa chỉ")), 490);
    sign(o, 44, 604, 31, "chevron-right");
    char wake[32];
    snprintf(wake, sizeof(wake), tr("Gọi bằng \"%s\""), WAKE_WORD);
    switch_tile(24, y + 118, v->wake, v->wake ? "microphone" : "microphone-off", wake, toggle_wake);
    switch_tile(367, y + 118, v->chime, v->chime ? "bell-ring" : "bell-off", tr("Tiếng ting khi nối"), toggle_chime);
}

static lv_obj_t *light_content(lv_obj_t *p, int i)
{
    sign(p, 46, 20, 13, i ? "weather-night" : "weather-sunny");
    lv_obj_t *l = word(p, 38, 207, 50, "");
    lv_obj_set_width(l, 100);
    lv_obj_set_style_text_align(l, LV_TEXT_ALIGN_RIGHT, 0);
    return l;
}

static void build_screen(int y)
{
    static const int IDLE[] = { 30, 60, 300, 600, 0 };
    note(page, 28, y + 14, tr("Nghỉ màn sau"));
    for (int i = 0; i < 5; i++) {
        char t[16];
        bool on = shown.idle == IDLE[i];
        idle_name(IDLE[i], t, sizeof(t));
        lv_obj_t *o = tile(24 + i * 271 / 2, y + 26, 130, 58, on ? CREAM : TIER[SCREEN].tile, on ? DARK : CREAM, pick_idle, IDLE[i]);
        lv_obj_center(squeeze(word(o, 26, 0, 0, t), 114));
    }
    note(page, 28, y + 112, tr("Độ sáng lúc nghỉ"));
    for (int i = 0; i < 2; i++) {
        meter(&light[i], 24 + i * 343, y + 124, 72, TIER[SCREEN].tile, i ? 0xa78bff : 0xffc15a, slide, i, light_content);
        show_light(i);
    }
    static const struct { text_size_t size; const char *name; } SIZE[TEXT_SIZES] = {
        { TEXT_SMALL, "Nhỏ" }, { TEXT_NORMAL, "Vừa" }, { TEXT_LARGE, "Lớn" }, { TEXT_LARGEST, "Rất lớn" } };
    squeeze(note(page, 28, y + 246, tr("Cỡ chữ")), 126);
    for (int i = 0; i < TEXT_SIZES; i++) {
        bool on = text_size() == SIZE[i].size;
        lv_obj_t *o = tile(164 + i * 135, y + 210, 127, 58, on ? CREAM : TIER[SCREEN].tile, on ? DARK : CREAM, pick_size, (int)SIZE[i].size);
        lv_obj_center(squeeze(word(o, 26, 0, 0, tr(SIZE[i].name)), 111));
    }
}

static void app_tile(int k, int y, int app, const char *name, const char *icon)
{
    bool on = shown.gesture[picking] == app;
    lv_obj_t *o = tile(24 + k % 5 * 137, y + 30 + k / 5 * 122, 124, 110, on ? CREAM : TIER[GESTURE].tile, on ? DARK : CREAM, pick_app, app);
    lv_obj_align(sign(o, 46, 0, 0, icon), LV_ALIGN_TOP_MID, 0, 14);
    lv_obj_align(squeeze(word(o, 22, 0, 0, name), 114), LV_ALIGN_BOTTOM_MID, 0, -12);
}

static void build_gesture(int y)
{
    static const struct { const char *name, *icon; } WAY[SWIPES] = {
        [SWIPE_UP] = { "Vuốt lên", "chevron-up" }, [SWIPE_DOWN] = { "Vuốt xuống", "chevron-down" },
        [SWIPE_LEFT] = { "Vuốt sang trái", "chevron-left" }, [SWIPE_RIGHT] = { "Vuốt sang phải", "chevron-right" } };
    const char *name, *icon;
    if (picking == SWIPE_NONE) {
        for (int i = 0; i < SWIPES; i++) {
            if (!app_get(shown.gesture[i], &name, &icon)) name = tr("Không mở gì");
            lv_obj_set_user_data(half_tile(24 + i % 2 * 343, y + i / 2 * 140, WAY[i].icon, tr(WAY[i].name), name, pick_swipe), (void *)(intptr_t)i);
        }
        return;
    }
    char t[48];
    snprintf(t, sizeof(t), tr("%s bằng 2 ngón thì mở"), tr(WAY[picking].name));
    note(page, 28, y + 14, t);
    app_tile(0, y, -1, tr("Không"), "close");
    for (int i = 0, k = 1; k < 10 && i < 16; i++) if (app_get(i, &name, &icon)) app_tile(k++, y, i, name, icon);
}

static void build_place(int y)
{
    link_tile(y, "map-marker", tr("Dùng cho thời tiết"), shown.place[0] ? shown.place : tr("Chọn nơi ở"), open_place);
    lv_obj_t *o = half_tile(24, y + 140, "moon-waning-crescent", tr("Im lặng mỗi đêm"), shown.nightly ? tr("22h đến 6h") : tr("Tắt"), toggle_nightly);
    if (shown.nightly) {
        lv_obj_set_style_bg_color(o, lv_color_hex(CREAM), 0);
        lv_obj_set_style_text_color(o, lv_color_hex(DARK), 0);
    }
    char t[40];
    snprintf(t, sizeof(t), tr("Giờ trên panel, %s"), shown.zone);
    fact(377, y + 162, 319, t, shown.clock);
}

static lv_obj_t *hold_content(lv_obj_t *p, int i)
{
    sign(p, 48, 20, 31, i ? "delete-outline" : "restart");
    squeeze(word(p, 28, 82, 47, i ? tr("Xóa mọi cài đặt") : tr("Khởi động lại")), 235);
    return note(p, 82, 79, "");
}

static void build_device(int y)
{
    char t[16];
    fact(48, y - 6, 186, tr("Phiên bản"), FIRMWARE_VERSION);
    fact(250, y - 6, 174, tr("Đã chạy"), shown.uptime);
    snprintf(t, sizeof(t), "%d MB", shown.mem);
    if (shown.mem) fact(440, y - 6, 256, tr("Bộ nhớ còn trống"), t);
    fact(48, y + 72, shown.update == UPDATE_OFF ? 648 : 327, "Device ID", device_id());
    static const char *const UPDATE[] = { [UPDATE_NONE] = "Không có bản mới", [UPDATE_CHECKING] = "Đang hỏi server", [UPDATE_DOWNLOADING] = "Đang tải",
        [UPDATE_READY] = "Cài bản mới", [UPDATE_UNREACHABLE] = "Không hỏi được", [UPDATE_FAILED] = "Tải bản mới hỏng" };
    if (shown.update != UPDATE_OFF) {
        lv_obj_t *o = tile(391, y + 62, 305, 84, TIER[DEVICE].tile, CREAM, tap_update, 0);
        char s[40];
        snprintf(s, sizeof(s), shown.update == UPDATE_DOWNLOADING ? "%s %d%%" : "%s", shown.update_wait ? tr("Chờ panel rảnh") : tr(UPDATE[shown.update]), shown.update_pct);
        note(o, 22, 34, tr("Cập nhật"));
        squeeze(word(o, 26, 22, 66, s), 265);
    }
    for (int i = 0; i < 2; i++) {
        meter(&hold[i], 24 + i * 343, y + 156, 110, i ? 0x5a2440 : TIER[DEVICE].tile, i ? 0xff7a7f : 0xffc15a, hold_btn, i, hold_content);
        meter_set(&hold[i], 0, hold_hint(i, false));
    }
}

/* ---- dựng màn ---- */

static void build_tier(int i)
{
    const tier_t *c = &TIER[i];
    bool full = tier == NONE, on = i == tier;
    int px = full ? 40 : on ? 36 : 26, iw = full ? 44 : on ? 40 : 30;
    int h = (i + 1 < TIERS ? top_of(i + 1) : 720) - top_of(i), mid = full ? h / 2 : on ? 46 : h / 2 + 1;
    lv_obj_t *o = box(page, 720, on ? 84 : h, lv_color_black());
    lv_obj_set_style_bg_opa(o, 0, 0);
    lv_obj_set_y(o, top_of(i));
    lv_obj_set_style_text_color(o, lv_color_hex(c->ink), 0);
    lv_obj_set_style_opa(o, LV_OPA_60, LV_STATE_PRESSED);
    lv_obj_add_event_cb(o, pick_tier, LV_EVENT_CLICKED, (void *)(intptr_t)i);
    sign(o, iw, 32, mid - iw / 2, c->icon);
    lv_obj_t *l = word(o, px, full || on ? 96 : 80, mid + px * 36 / 100, tr(c->name));
    if (px > 30) lv_obj_set_style_text_letter_space(l, -1, 0);
    if (on) { sign(o, 44, 648, mid - 22, "chevron-up"); return; }

    char t[80];
    if (i == NET) snprintf(t, sizeof(t), "%s", shown.wifi ? shown.ssid : tr("Chưa kết nối"));
    else if (i == VOICE) snprintf(t, sizeof(t), shown.wake ? tr("Gọi bằng \"%s\"") : tr("Đã tắt \"%s\""), WAKE_WORD);
    else if (i == SCREEN && !shown.idle) snprintf(t, sizeof(t), tr("Luôn sáng"));
    else if (i == SCREEN) { snprintf(t, sizeof(t), tr("Nghỉ sau ")); idle_name(shown.idle, t + strlen(t), sizeof(t) - strlen(t)); }
    else if (i == GESTURE) {
        int n = 0;
        for (int k = 0; k < SWIPES; k++) n += shown.gesture[k] >= 0;
        snprintf(t, sizeof(t), n ? tr("%d hướng") : tr("Chưa đặt"), n);
    }
    else if (i == PLACE) snprintf(t, sizeof(t), "%s", shown.place[0] ? shown.place : tr("Chưa chọn"));
    else snprintf(t, sizeof(t), "%s%s", tr("Bản "), FIRMWARE_VERSION);
    px = full ? 28 : 22;
    l = word(o, px, 368, mid + px * 36 / 100, t);
    clip_to(l, 320);
    lv_obj_set_style_text_align(l, LV_TEXT_ALIGN_RIGHT, 0);
    lv_obj_set_style_text_opa(l, 217, 0);
}

static void build(void)
{
    static void (*const INSIDE[TIERS])(int y) = { build_net, build_voice, build_screen, build_gesture, build_place, build_device };
    lv_obj_clean(root_obj);
    mic_btn = NULL;
    if (shown.power == POWER_LEAVING) {
        stage_sail(root_obj, setup_sail2_data, setup_sail2_size, 0x221a45, 0xff8d5c, tr("Hẹn gặp lại"),
                   erasing ? tr("Đang xóa cài đặt và khởi động lại") : tr("Đang khởi động lại"));
        return;
    }
    page = box(root_obj, 720, 720, lv_color_black());
    lv_obj_set_style_radius(page, 0, 0);
    lv_obj_set_style_bg_opa(page, 0, 0);
    lv_obj_set_style_text_color(page, lv_color_hex(CREAM), 0);
    lv_obj_add_event_cb(page, draw, LV_EVENT_DRAW_MAIN, NULL);
    header_btn(page, 8, 8, "chevron-left", back);
    word(page, 34, 92, 63, tr("Hệ thống"));
    mic_btn = wake_mic(page, 290);
    lv_obj_set_y(mic_btn, 8);
    lang_switch(page, 544, 21);
    for (int i = 0; i < TIERS; i++) build_tier(i);
    if (tier == NONE) return;
    page = box(page, 720, 720, lv_color_black());                    /* lớp trong suốt, để chữ lấy màu của tầng */
    lv_obj_set_style_bg_opa(page, 0, 0);
    lv_obj_remove_flag(page, LV_OBJ_FLAG_CLICKABLE);
    lv_obj_set_style_text_color(page, lv_color_hex(TIER[tier].ink), 0);
    INSIDE[tier](top_of(tier) + 88);
}

static void tick(lv_timer_t *t)
{
    (void)t;
    view_t v;
    read_view(&v);
    if (mic_btn) wake_mic_update(mic_btn);
    if (shown.tier == SCREEN && shown.power != POWER_LEAVING && !finger_down()) for (int i = 0; i < 2; i++) show_light(i);       /* đổi từ trang web */
    if (!memcmp(&v, &shown, sizeof(v)) || (finger_down() && v.power != POWER_LEAVING)) return;
    shown = v;
    build();
}

static void create(lv_obj_t *root)
{
    root_obj = root;
    boat = scene_decode(timer_boat_data, timer_boat_size, true);
    read_view(&shown);
    build();
    timer = lv_timer_create(tick, 200, NULL);
}

static void destroy(void)
{
    lv_timer_delete(timer);
    if (boat) lv_draw_buf_destroy(boat);
}

const screen_t screen_system = { .create = create, .destroy = destroy, .ring = { 0x2b70ab, 0x8fd3ff } };

void system_open(void)
{
    tier = NONE;
    picking = SWIPE_NONE;
    screen_open(&screen_system);
}
