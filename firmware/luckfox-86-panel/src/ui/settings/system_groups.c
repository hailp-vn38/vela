/* Bên trong tám nhóm cài đặt. Ba loại ô: có mũi tên thì mở màn khác, có công tắc thì bật tắt, có phần tô thì kéo.
 * Mẫu: docs/giao-dien/cai-dat.html */
#include "system.h"
#include "album.h"
#include "apps.h"
#include "backlight.h"
#include "chime.h"
#include "city.h"
#include "device.h"
#include "lang.h"
#include "land.h"
#include "quiet.h"
#include "scene.h"
#include "screens.h"
#include "slider.h"
#include "speakers.h"
#include "stage.h"
#include "updater.h"
#include "wake_word.h"
#include "widgets.h"
#include <stdio.h>
#include <string.h>

#define Y 140                                 /* hàng đầu tiên */
#define ROW 124
#define NEXT 136                              /* hàng này tới hàng sau */
#define HALF 330
#define HOLD_MS 3000

static lv_obj_t *page;

/* ---- mảnh dựng ---- */

static lv_obj_t *word(lv_obj_t *p, int px, int x, int baseline, const char *t) { return ink(text_at(p, fonts_make(px), C_TEXT, x, baseline, t)); }

/* Dòng chữ phụ, nhạt hơn */
static lv_obj_t *note(lv_obj_t *p, int px, int x, int baseline, const char *t)
{
    lv_obj_t *l = word(p, px, x, baseline, t);
    lv_obj_set_style_text_opa(l, 215, 0);
    return l;
}

static lv_obj_t *sign(lv_obj_t *p, int px, int x, int y, const char *icon) { return ink(lbl(p, icon_font(px), C_TEXT, x, y, icon_utf8(icon))); }

/* on: đang bật hoặc đang được chọn. cb nhận arg qua lv_event_get_user_data() */
static lv_obj_t *tile(int x, int y, int w, int h, bool on, lv_event_cb_t cb, int arg)
{
    lv_obj_t *o = stage_button(page, x, y, w, h, lv_color_hex(on ? CREAM : group_tile()), NULL);
    lv_obj_set_style_radius(o, 28, 0);
    lv_obj_set_style_text_color(o, lv_color_hex(on ? DARK : group_ink()), 0);
    if (city_on()) city_glass(o, on ? CREAM : group_tile(), on);
    if (cb) lv_obj_add_event_cb(o, cb, LV_EVENT_CLICKED, (void *)(intptr_t)arg);
    else lv_obj_remove_flag(o, LV_OBJ_FLAG_CLICKABLE);
    return o;
}

/* Hàng rộng: hình, tên nhỏ, giá trị */
static lv_obj_t *row(int y, bool on, const char *icon, const char *name, const char *value, int w, lv_event_cb_t cb, int arg)
{
    lv_obj_t *o = tile(24, y, 672, ROW, on, cb, arg);
    sign(o, 56, 26, 34, icon);
    squeeze(note(o, 22, 108, 46, name), w);
    lv_obj_t *l = word(o, 30, 108, 85, value);
    lv_label_set_long_mode(l, LV_LABEL_LONG_DOT);
    lv_obj_set_size(l, w, lv_obj_get_style_text_font(l, 0)->line_height);
    squeeze(l, w);
    return o;
}

static void link_row(int y, const char *icon, const char *name, const char *value, lv_event_cb_t cb, int arg)
{
    sign(row(y, false, icon, name, value, 490, cb, arg), 44, 604, 40, "chevron-right");
}

/* Nửa hàng, mở màn khác. i: 0 bên trái, 1 bên phải */
static void half_link(int i, int y, const char *icon, const char *name, const char *value, lv_event_cb_t cb, int arg)
{
    lv_obj_t *o = tile(24 + i * 342, y, HALF, ROW, false, cb, arg);
    sign(o, 48, 20, 38, icon);
    squeeze(note(o, 22, 84, 46, name), 230);
    lv_obj_t *l = word(o, 26, 84, 85, value);
    lv_label_set_long_mode(l, LV_LABEL_LONG_DOT);
    lv_obj_set_size(l, 240, lv_obj_get_style_text_font(l, 0)->line_height);
    squeeze(l, 240);
}

static void switch_row(int y, bool on, const char *icon, const char *name, const char *value, lv_event_cb_t cb)
{
    lv_obj_t *o = row(y, on, icon, name, value, 420, cb, 0), *slot = box(o, 100, 56, lv_color_hex(on ? 0xffc15a : DARK));
    lv_obj_set_pos(slot, 546, 34);
    lv_obj_set_style_radius(slot, 28, 0);
    lv_obj_remove_flag(slot, LV_OBJ_FLAG_CLICKABLE);
    if (!on) lv_obj_set_style_bg_opa(slot, 90, 0);
    lv_obj_t *knob = box(slot, 44, 44, lv_color_hex(on ? DARK : CREAM));
    lv_obj_set_pos(knob, on ? 50 : 6, 6);
    lv_obj_set_style_radius(knob, 22, 0);
    lv_obj_remove_flag(knob, LV_OBJ_FLAG_CLICKABLE);
}

static void heading(int y, const char *t) { squeeze(note(page, 24, 30, y + 22, t), 660); }

static void fact(int x, int y, int w, const char *name, const char *value)
{
    squeeze(note(page, 22, x, y + 21, name), w);
    squeeze(word(page, 30, x, y + 59, value), w);
}

static void choice(int x, int y, int w, int h, bool on, int px, const char *t, lv_event_cb_t cb, int arg)
{
    lv_obj_center(squeeze(word(tile(x, y, w, h, on, cb, arg), px, 0, 0, t), w - 14));
}

/* ---- bốn thanh kéo ---- */

static int day_get(void) { return screensaver_light(false); }
static int night_get(void) { return screensaver_light(true); }
static void day_set(int v, bool save) { screensaver_set_light(false, v, save); }
static void night_set(int v, bool save) { screensaver_set_light(true, v, save); }
static const level_t level_day = { "Sáng ban ngày", "weather-sunny", BACKLIGHT_MIN, day_get, day_set };
static const level_t level_night = { "Sáng ban đêm", "weather-night", BACKLIGHT_MIN, night_get, night_set };

enum { VOLUME, BRIGHT, DAY, NIGHT, LEVELS };
static slider_t slider[LEVELS];
static meter_t hold[2];

static void level_row(int i, int y, int h)
{
    static const struct { const level_t *level; uint32_t color; } LEVEL[LEVELS] = {
        [VOLUME] = { &level_volume, CREAM }, [BRIGHT] = { &level_bright, 0xffc15a }, [DAY] = { &level_day, 0xffc15a }, [NIGHT] = { &level_night, 0xa78bff } };
    uint32_t color = land_on() && i != NIGHT ? land()->ripe : LEVEL[i].color;
    slider_create(page, &slider[i], LEVEL[i].level, 24, y, h, group_tile(), color);
    if (city_on()) city_glass(slider[i].meter.obj, color, false);
}

/* ---- thao tác ---- */

static int arg_of(lv_event_t *e) { return (int)(intptr_t)lv_event_get_user_data(e); }
static void open_wifi(lv_event_t *e) { (void)e; screen_open(&screen_wifi); }
static void open_web(lv_event_t *e) { (void)e; screen_open(&screen_web); }
static void open_speaker(lv_event_t *e) { (void)e; screen_open(&screen_speaker); }
static void open_server(lv_event_t *e) { (void)e; screen_open(&screen_server); }
static void open_place(lv_event_t *e) { (void)e; place_open(&screen_system); }
static void open_slogan(lv_event_t *e) { (void)e; screen_open(&screen_slogan); }
static void open_inner(lv_event_t *e) { nav.inner = arg_of(e); system_refresh(); }
static void toggle_wake(lv_event_t *e) { (void)e; voice_set_wake(!voice_wake_enabled()); system_refresh(); }
static void toggle_chime(lv_event_t *e) { (void)e; chime_set(!chime_enabled()); system_refresh(); }
static void toggle_quiet(lv_event_t *e) { (void)e; system_no_clock = !quiet_set(!quiet_on(), 0, time(NULL)); system_refresh(); }
static void toggle_nightly(lv_event_t *e) { (void)e; quiet_set_nightly(!quiet_nightly()); system_refresh(); }
static void tap_update(lv_event_t *e) { (void)e; updater_tap(); system_refresh(); }
static void pick_size(lv_event_t *e) { text_size_set((text_size_t)arg_of(e)); screen_reload(); }
static void pick_theme(lv_event_t *e) { theme_set((theme_t)arg_of(e)); screen_reload(); }
static void pick_lang(lv_event_t *e) { lang_set((lang_t)arg_of(e)); screen_reload(); }
static void pick_idle(lv_event_t *e) { screensaver_set_idle(arg_of(e)); system_refresh(); }
static void pick_photos(lv_event_t *e) { photo_frame_set((photos_t)arg_of(e)); system_refresh(); }
static void pick_every(lv_event_t *e) { photo_frame_set_every(arg_of(e)); system_refresh(); }
static void renew_scenery(lv_event_t *e) { (void)e; scenery_refresh(); system_refresh(); }
static void pick_swipe(lv_event_t *e) { nav.picking = arg_of(e); system_refresh(); }
static void pick_app(lv_event_t *e) { gesture_set(nav.picking, arg_of(e)); nav.picking = SWIPE_NONE; system_refresh(); }

/* ---- giờ im lặng ---- */

static int edge[2];                           /* đang chỉnh: từ, đến */
static lv_obj_t *edge_lbl[2];

static void show_edge(int i)
{
    char t[8];
    snprintf(t, sizeof(t), "%02d:%02d", edge[i] / 60, edge[i] % 60);
    lv_label_set_text(edge_lbl[i], t);
}

/* Mỗi lần chạm đổi nửa tiếng, giữ thì chạy tiếp; nhả tay mới lưu */
static void step_edge(lv_event_t *e)
{
    int arg = arg_of(e), i = arg / 2, *m = &edge[i];
    lv_event_code_t code = lv_event_get_code(e);
    if (code == LV_EVENT_RELEASED || code == LV_EVENT_PRESS_LOST) { quiet_set_hours(edge[0], edge[1]); return; }
    if (code != LV_EVENT_PRESSED && code != LV_EVENT_LONG_PRESSED_REPEAT) return;
    do *m = arg % 2 ? (*m / 30 + 1) * 30 % 1440 : (*m + 1410 + (30 - *m % 30) % 30) % 1440; while (edge[0] == edge[1]);
    show_edge(i);
}

static void edge_tile(int i, int y)
{
    int x = 24 + i * 342;
    lv_obj_t *o = tile(x, y, HALF, 176, false, NULL, 0);
    lv_obj_align(note(o, 24, 0, 0, i ? tr("Đến") : tr("Từ")), LV_ALIGN_TOP_MID, 0, 16);
    edge_lbl[i] = ink(lbl(o, fonts_exact(58), C_TEXT, 0, 0, ""));
    show_edge(i);
    lv_obj_align(edge_lbl[i], LV_ALIGN_CENTER, 0, 16);
    for (int k = 0; k < 2; k++) {
        lv_obj_t *b = tile(x + k * (HALF - 78), y, 78, 176, false, NULL, 0);
        lv_obj_add_flag(b, LV_OBJ_FLAG_CLICKABLE);
        lv_obj_add_event_cb(b, step_edge, LV_EVENT_ALL, (void *)(intptr_t)(i * 2 + k));
        lv_obj_center(sign(b, 52, 0, 0, k ? "chevron-right" : "chevron-left"));
    }
}

/* ---- giữ để khởi động lại, xóa cài đặt ---- */

static uint32_t held_at;

static const char *hold_hint(int i, bool on)
{
    if (on) return i ? tr("Cả Wi-Fi, lời nhắc") : tr("Giữ tiếp");
    return shown.power == POWER_FAILED && i == system_erasing ? tr("Chưa làm được") : tr("Giữ 3 giây");
}

static void hold_btn(lv_event_t *e)
{
    int i = arg_of(e);
    lv_event_code_t code = lv_event_get_code(e);
    if (code == LV_EVENT_PRESSED) held_at = lv_tick_get();
    if (code == LV_EVENT_RELEASED || code == LV_EVENT_PRESS_LOST) meter_set(&hold[i], 0, hold_hint(i, false));
    if (code != LV_EVENT_PRESSING) return;
    uint32_t ms = LV_MIN(lv_tick_elaps(held_at), HOLD_MS);
    meter_set(&hold[i], (int)(ms * 100 / HOLD_MS), hold_hint(i, true));
    if (ms < HOLD_MS) return;
    lv_indev_wait_release(lv_indev_active());
    system_erasing = i;
    power_restart(i);
    system_refresh();
}

static lv_obj_t *hold_content(lv_obj_t *p, const void *arg, int h)
{
    int i = (int)(intptr_t)arg;
    (void)h;
    sign(p, 46, 24, 16, i ? "delete-outline" : "restart");
    squeeze(word(p, 30, 26, 98, i ? tr("Xóa mọi cài đặt") : tr("Khởi động lại")), HALF - 44);
    return squeeze(note(p, 22, 26, 131, ""), HALF - 44);
}

/* ---- từng nhóm ---- */

static void build_net(void)
{
    static const char *const NAME[] = { "Wi-Fi, sóng yếu", "Wi-Fi, sóng vừa", "Wi-Fi, sóng khá", "Wi-Fi, sóng mạnh" };
    int bars = shown.dbm >= -55 ? 4 : shown.dbm >= -65 ? 3 : shown.dbm >= -75 ? 2 : 1;
    char t[24];
    snprintf(t, sizeof(t), "wifi-strength-%d", bars);
    if (shown.wifi) link_row(Y, t, tr(NAME[bars - 1]), shown.ssid, open_wifi, 0);
    else link_row(Y, "wifi-off", tr("Chưa kết nối"), tr("Chọn Wi-Fi"), open_wifi, 0);
    link_row(Y + NEXT, "connection", tr("Trang web của panel"), !strncmp(shown.web, "http://", 7) ? shown.web + 7 : shown.web, open_web, 0);
    snprintf(t, sizeof(t), "%d dBm", shown.dbm);
    if (shown.wifi) fact(50, Y + 2 * NEXT + 14, 600, tr("Cường độ sóng"), t);
}

static void build_sound(void)
{
    level_row(VOLUME, Y, 180);
    switch_row(Y + 192, shown.chime, shown.chime ? "bell-ring" : "bell-off", tr("Tiếng ting khi nối"), shown.chime ? tr("Bật") : tr("Tắt"), toggle_chime);
    if (speakers()->ready) link_row(Y + 192 + NEXT, "speaker-bluetooth", tr("Loa Bluetooth"), shown.speaker < 0 ? tr("Chưa nối") : speaker_at(shown.speaker)->name, open_speaker, 0);
}

static void build_voice(void)
{
    char t[32];
    snprintf(t, sizeof(t), tr("Gọi bằng \"%s\""), WAKE_WORD);
    switch_row(Y, shown.wake, shown.wake ? "microphone" : "microphone-off", t, shown.wake ? tr("Luôn lắng nghe") : tr("Chạm micro để nói"), toggle_wake);
    const char *state = shown.link == LINK_OK ? tr("Server, đã kết nối") : shown.link == LINK_UNREACHABLE ? tr("Server, không kết nối được")
                      : shown.link == LINK_FAIL ? tr("Server, chưa mở được phiên") : shown.link == LINK_CHECKING ? tr("Server, đang kết nối") : "Server";
    link_row(Y + NEXT, shown.link == LINK_UNREACHABLE ? "server-off" : "server", state, shown.server[0] ? shown.server : tr("Chưa đặt địa chỉ"), open_server, 0);
}

static void build_quiet(void)
{
    char t[24];
    snprintf(t, sizeof(t), tr("Đến %s"), shown.until);
    switch_row(Y, shown.quiet, "moon-waning-crescent", tr("Im lặng ngay bây giờ"), shown.quiet ? t : shown.no_clock ? tr("Chưa có giờ") : tr("Tắt"), toggle_quiet);
    hours_name(shown.from, shown.to, t, sizeof(t));
    switch_row(Y + NEXT, shown.nightly, "weather-night", tr("Tự bật mỗi đêm"), shown.nightly ? t : tr("Tắt"), toggle_nightly);
    edge[0] = shown.from;
    edge[1] = shown.to;
    for (int i = 0; i < 2; i++) edge_tile(i, Y + 2 * NEXT);
    heading(Y + 2 * NEXT + 194, tr("Báo thức và hẹn giờ vẫn reo."));
}

static const char *const THEME_NAME[THEMES] = { [THEME_BAY] = "Vịnh biển", [THEME_TERRACE] = "Ruộng bậc thang", [THEME_CITY] = "Thành phố" };

static void build_screen(void)
{
    static const struct { text_size_t size; const char *name; int px; } SIZE[TEXT_SIZES] = {
        { TEXT_SMALL, "Nhỏ", 38 }, { TEXT_NORMAL, "Vừa", 46 }, { TEXT_LARGE, "Lớn", 54 }, { TEXT_LARGEST, "Rất lớn", 62 } };
    level_row(BRIGHT, Y, ROW);
    heading(Y + 148, tr("Cỡ chữ"));
    for (int i = 0; i < TEXT_SIZES; i++) {
        lv_obj_t *o = tile(24 + i * 171, Y + 190, 159, 148, text_size() == SIZE[i].size, pick_size, (int)SIZE[i].size);
        lv_obj_t *l = ink(text_at(o, fonts_exact(SIZE[i].px), C_TEXT, 0, 80, "Aa"));
        lv_obj_set_width(l, 159);
        lv_obj_set_style_text_align(l, LV_TEXT_ALIGN_CENTER, 0);
        lv_obj_align(squeeze(word(o, 24, 0, 0, tr(SIZE[i].name)), 145), LV_ALIGN_BOTTOM_MID, 0, -14);
    }
    char t[24];
    int n = 0;
    for (int k = 0; k < SWIPES; k++) n += shown.gesture[k] >= 0;
    snprintf(t, sizeof(t), n ? tr("%d hướng") : tr("Chưa đặt"), n);
    half_link(0, Y + 362, "image", tr("Cảnh nền"), tr(THEME_NAME[theme_get()]), open_inner, INNER_THEME);
    half_link(1, Y + 362, "tablet", tr("Vuốt 2 ngón"), t, open_inner, INNER_SWIPES);
}

/* Ảnh xem trước là cảnh ban ngày của từng theme */
static void build_theme(void)
{
    for (int i = 0; i < THEMES; i++) {
        picture_t p = theme_picture((theme_t)i, SCENE_DAY);
        lv_obj_t *o = tile(24 + i % 2 * 342, Y + i / 2 * 284, HALF, 272, theme_get() == (theme_t)i, pick_theme, i);
        lv_obj_t *view = box(o, 306, 200, lv_color_hex(DARK));         /* phần giữa của cảnh */
        lv_obj_set_pos(view, 12, 12);
        lv_obj_remove_flag(view, LV_OBJ_FLAG_CLICKABLE);
        lv_obj_t *img = stage_picture(view, p.file, *p.size, false);
        lv_image_set_pivot(img, 0, 0);
        lv_image_set_scale(img, LV_SCALE_NONE * 306 / 720 + 1);      /* làm tròn lên, không thì hở mép phải */
        lv_obj_set_pos(img, 0, -46);
        lv_obj_align(squeeze(word(o, 28, 0, 0, tr(THEME_NAME[i])), HALF - 24), LV_ALIGN_BOTTOM_MID, 0, -18);
    }
}

static void build_swipes(void)
{
    static const char *const ICON[SWIPES] = { [SWIPE_UP] = "chevron-up", [SWIPE_DOWN] = "chevron-down", [SWIPE_LEFT] = "chevron-left", [SWIPE_RIGHT] = "chevron-right" };
    const char *name, *icon;
    for (int i = 0; i < SWIPES; i++) {
        if (!app_get(shown.gesture[i], &name, &icon)) name = tr("Không mở gì");
        link_row(Y + i * NEXT, ICON[i], swipe_name(i), name, pick_swipe, i);
    }
}

static void app_tile(int k, int app, const char *name, const char *icon)
{
    lv_obj_t *o = tile(24 + k % 4 * 171, Y + k / 4 * 182, 159, 170, shown.gesture[nav.picking] == app, pick_app, app);
    lv_obj_align(sign(o, 60, 0, 0, icon), LV_ALIGN_TOP_MID, 0, 30);
    lv_obj_align(squeeze(word(o, 22, 0, 0, name), 145), LV_ALIGN_BOTTOM_MID, 0, -26);
}

static void build_apps(void)
{
    const char *name, *icon;
    app_tile(0, -1, tr("Không mở gì"), "close");
    for (int i = 0, k = 1; k < 12 && i < 16; i++) if (app_get(i, &name, &icon)) app_tile(k++, i, name, icon);
}

static const char *const PHOTOS[] = { [PHOTOS_OFF] = "Không", [PHOTOS_ALBUM] = "Album", [PHOTOS_SCENERY] = "Phong cảnh" };

static void build_saver(void)
{
    static const int IDLE[] = { 30, 60, 300, 600, 0 };
    heading(Y - 6, tr("Nghỉ màn sau"));
    for (int i = 0; i < 5; i++) {
        char t[16];
        idle_name(IDLE[i], t, sizeof(t));
        choice(24 + i * 136, Y + 36, 128, 92, shown.idle == IDLE[i], 26, t, pick_idle, IDLE[i]);
    }
    level_row(DAY, Y + 148, 112);
    level_row(NIGHT, Y + 272, 112);
    half_link(0, Y + 396, "image", tr("Ảnh màn chờ"), tr(PHOTOS[shown.photos]), open_inner, INNER_PHOTOS);
    half_link(1, Y + 396, "format-quote-close", "Slogan", shown.slogan[0] ? shown.slogan : tr("Chưa đặt"), open_slogan, 0);
}

static void build_photos(void)
{
    static const struct { int s; const char *name; } EVERY[] = { { 30, "30 giây" }, { 300, "5 phút" }, { 1800, "30 phút" }, { 3600, "1 giờ" } };
    static const photos_t ORDER[] = { PHOTOS_SCENERY, PHOTOS_ALBUM, PHOTOS_OFF };
    const scenery_t *s = &shown.scenery;
    char t[64], name[24];
    heading(Y - 6, tr("Hiện ảnh"));
    for (int i = 0; i < 3; i++) choice(24 + i * 228, Y + 36, 216, 104, shown.photos == ORDER[i], 28, tr(PHOTOS[ORDER[i]]), pick_photos, ORDER[i]);
    if (shown.photos == PHOTOS_OFF) return;
    heading(Y + 164, tr("Đổi ảnh sau"));
    for (int i = 0; i < 4; i++) choice(24 + i * 170, Y + 206, 162, 104, shown.every == EVERY[i].s, 28, tr(EVERY[i].name), pick_every, EVERY[i].s);
    if (shown.photos == PHOTOS_ALBUM) {
        snprintf(t, sizeof(t), tr_n("%d ảnh", shown.album), shown.album);
        fact(50, Y + 340, 600, tr("Trong album"), shown.album ? t : tr("Chưa có ảnh"));
        return;
    }
    if (s->failed) snprintf(t, sizeof(t), "%s", tr("Chưa tải được, đang thử lại"));
    else if (s->left) snprintf(t, sizeof(t), tr("Đang tải, còn %d ảnh"), s->left);
    else snprintf(t, sizeof(t), "%s", tr("Thay bộ mới ngay"));
    snprintf(name, sizeof(name), tr_n("%d ảnh", s->count), s->count);
    row(Y + 340, false, "refresh", name, t, 540, s->left && !s->failed ? NULL : renew_scenery, 0);
    heading(Y + 480, tr("Lấy từ picsum.photos, hai tiếng thêm một ảnh mới"));
}

static void build_place(void)
{
    link_row(Y, "map-marker", tr("Dùng cho thời tiết"), shown.place[0] ? shown.place : tr("Chọn nơi ở"), open_place, 0);
    heading(Y + 148, tr("Ngôn ngữ"));
    choice(24, Y + 190, HALF, ROW, lang_get() == LANG_VI, 34, "Tiếng Việt", pick_lang, LANG_VI);
    choice(366, Y + 190, HALF, ROW, lang_get() == LANG_EN, 34, "English", pick_lang, LANG_EN);
    fact(50, Y + 340, 400, tr("Giờ trên panel"), shown.clock);
    fact(480, Y + 340, 200, tr("Múi giờ"), shown.zone);
}

static void build_device(void)
{
    static const char *const UPDATE[] = { [UPDATE_OFF] = "Chỉ cài bằng dây", [UPDATE_NONE] = "Không có bản mới", [UPDATE_CHECKING] = "Đang hỏi server", [UPDATE_DOWNLOADING] = "Đang tải",
        [UPDATE_READY] = "Cài bản mới", [UPDATE_UNREACHABLE] = "Không hỏi được", [UPDATE_FAILED] = "Tải bản mới hỏng" };
    char t[48], s[40];
    snprintf(t, sizeof(t), "%s%s", tr("Bản "), FIRMWARE_VERSION);
    snprintf(s, sizeof(s), shown.update == UPDATE_DOWNLOADING ? "%s %d%%" : "%s", shown.update_wait ? tr("Chờ panel rảnh") : tr(UPDATE[shown.update]), shown.update_pct);
    row(Y, shown.update == UPDATE_READY, "update", t, s, 540, shown.update == UPDATE_OFF ? NULL : tap_update, 0);
    fact(50, Y + 142, 300, tr("Đã chạy"), shown.uptime);
    snprintf(t, sizeof(t), "%d MB", shown.mem);
    if (shown.mem) fact(366, Y + 142, 320, tr("Bộ nhớ còn trống"), t);
    fact(50, Y + 232, 640, "Device ID", device_id());
    for (int i = 0; i < 2; i++) {
        lv_obj_t *o = tile(24 + i * 342, Y + 340, HALF, 150, false, NULL, 0);
        lv_obj_add_flag(o, LV_OBJ_FLAG_CLICKABLE);
        lv_obj_add_event_cb(o, hold_btn, LV_EVENT_ALL, (void *)(intptr_t)i);
        lv_obj_set_style_opa(o, LV_OPA_COVER, LV_STATE_PRESSED);
        if (i && city_on()) city_glass(o, 0xff5a7a, false);
        else if (i) lv_obj_set_style_bg_color(o, lv_color_hex(0x5a2440), 0);
        meter_create(&hold[i], o, i ? 0xff7a7f : 0xffc15a, hold_content, (void *)(intptr_t)i);
        meter_set(&hold[i], 0, hold_hint(i, false));
    }
}

void group_build(lv_obj_t *p)
{
    static void (*const INSIDE[GROUPS])(void) = { build_net, build_sound, build_voice, build_quiet, build_screen, build_saver, build_place, build_device };
    static void (*const INNER[])(void) = { [INNER_PHOTOS] = build_photos, [INNER_SWIPES] = build_swipes, [INNER_THEME] = build_theme };
    page = p;
    if (nav.picking != SWIPE_NONE) build_apps();
    else if (nav.inner) INNER[nav.inner]();
    else INSIDE[nav.group]();
}

void group_update(void) { for (int i = 0; i < LEVELS; i++) if (slider[i].meter.obj) slider_update(&slider[i]); }

void group_clear(void) { memset(slider, 0, sizeof(slider)); }
