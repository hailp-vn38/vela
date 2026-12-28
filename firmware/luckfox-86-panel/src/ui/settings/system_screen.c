/* Màn Cài đặt: tám nhóm là tám tầng nước, chạm thì nhóm đó mở ra cả màn (system_groups.c).
 * Dựng lại cả màn khi có gì đổi (view_t), trừ lúc ngón tay còn trên màn. Mẫu: docs/giao-dien/cai-dat.html */
#include "system.h"
#include "album.h"
#include "backlight.h"
#include "chime.h"
#include "city.h"
#include "device.h"
#include "forecast.h"
#include "lang.h"
#include "land.h"
#include "photo_frame.h"
#include "quiet.h"
#include "reminder.h"
#include "scene.h"
#include "screens.h"
#include "speaker.h"
#include "speakers.h"
#include "stage.h"
#include "sysinfo.h"
#include "updater.h"
#include "wake_word.h"
#include "web.h"
#include "web_panel.h"
#include "widgets.h"
#include <stdio.h>
#include <string.h>
#include <time.h>

#define TOP 112                               /* mặt nước */
#define TIER ((720 - TOP) / GROUPS)
#define BOAT 84
#define BOAT_X 478
#define SUN_X 606
#define SLIDE_Y (TOP + WAVE_H / 2)             /* dưới mép sóng thì trượt; trời, thuyền và mép sóng đứng yên */
#define SLIDE_MS 280

const group_t GROUP[GROUPS] = {
    { "Mạng", "wifi", 0x8fd3ff, 0x6fbdf0, DARK },
    { "Âm thanh", "volume-high", 0x74c0f2, 0x55a6de, DARK },
    { "Trợ lý", "microphone", 0x5aace2, 0x3f93cd, DARK },
    { "Không làm phiền", "moon-waning-crescent", 0x2f78b5, 0x225f95, CREAM },
    { "Màn hình", "brightness-6", 0x28689f, 0x1c5283, CREAM },
    { "Màn chờ", "image", 0x205789, 0x17436d, CREAM },
    { "Nơi ở và ngôn ngữ", "map-marker", 0x184672, 0x113658, CREAM },
    { "Thiết bị", "information-outline", 0x102f55, 0x1c4270, CREAM },
};

extern const unsigned char timer_boat_data[], setup_sail2_data[];
extern const size_t timer_boat_size, setup_sail2_size;

static const uint32_t GLOW[GROUPS] = { 0x8fd3ff, 0xffc15a, 0x7fe0b8, 0xa78bff, 0xffc15a, 0xff8d5c, 0xffa3bd, 0xdfe7f5 };          /* hình của từng nhóm trên kính */
static const city_t CITY = { .clear = 104, .from = 330, .dim = 46 };
#define GLASS_ROW 73                          /* tám dòng trên một tấm kính */

nav_t nav = { NONE, INNER_NONE, SWIPE_NONE };
view_t shown;
bool system_no_clock, system_erasing;
static lv_obj_t *root_obj, *mic_btn, *title;
static lv_obj_t *slide;                       /* đang trượt: hai ảnh chụp cạnh nhau, che màn thật */
static lv_draw_buf_t *slide_px[2];
static lv_timer_t *timer;
static lv_draw_buf_t *boat;

/* ---- dữ liệu ---- */

void idle_name(int s, char *out, size_t cap)
{
    if (!s) snprintf(out, cap, tr("Không"));
    else snprintf(out, cap, s < 60 ? tr("%d giây") : tr("%d phút"), s < 60 ? s : s / 60);
}

void hours_name(int from, int to, char *out, size_t cap)
{
    snprintf(out, cap, "%02d:%02d–%02d:%02d", from / 60, from % 60, to / 60, to % 60);
}

const char *swipe_name(int i)
{
    static const char *const NAME[SWIPES] = { [SWIPE_UP] = "Vuốt lên", [SWIPE_DOWN] = "Vuốt xuống", [SWIPE_LEFT] = "Vuốt sang trái", [SWIPE_RIGHT] = "Vuốt sang phải" };
    return tr(NAME[i]);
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

static void read_quiet(view_t *v)
{
    time_t now = time(NULL);
    v->nightly = quiet_nightly();
    quiet_hours(&v->from, &v->to);
    v->quiet = quiet_at(now);
    v->no_clock = system_no_clock;
    if (v->quiet) reminder_clock(quiet_end(now), v->until, sizeof(v->until));
}

static void read_view(view_t *v)
{
    wifi_status_t st;
    int g = nav.group;
    bool all = g == NONE;                     /* màn tổng tóm tắt mọi nhóm */
    memset(v, 0, sizeof(*v));                 /* so bằng memcmp nên phần thừa sau chuỗi cũng phải bằng 0 */
    memcpy(&v->nav, &nav, sizeof(nav));
    v->power = power_state();
    v->speaker = speakers()->on;
    if (all || g == NET) {
        wifi_get(NULL, 0, &st, NULL, NULL, 0);
        v->wifi = st.connected;
        if (v->wifi) snprintf(v->ssid, sizeof(v->ssid), "%s", st.ssid);
    }
    if (all || g == VOICE) v->wake = voice_wake_enabled();
    if (all || g == QUIET) read_quiet(v);
    if (all || g == SAVER) v->idle = screensaver_idle();
    if (all || g == PLACE) forecast_place(v->place, sizeof(v->place));
    if (all || g == DEVICE) v->update = update_state(&v->update_pct);
    if (all) {
        v->volume = speaker_volume();
        v->bright = backlight_get();
        v->update_pct = 0;
    } else if (g == NET) {
        if (v->wifi) v->dbm = st.signal;
        if (!web_enabled()) snprintf(v->web, sizeof(v->web), tr("Đang tắt"));
        else if (!web_address(v->web, sizeof(v->web))) snprintf(v->web, sizeof(v->web), web_state() == WEB_FAILED ? tr("Không mở được") : tr("Đang chờ mạng"));
    } else if (g == SOUND) {
        v->chime = chime_enabled();
    } else if (g == VOICE) {
        v->link = voice_link(NULL, 0);
        server_address(v->server, sizeof(v->server));
    } else if (g == SCREEN) {
        for (int i = 0; i < SWIPES; i++) v->gesture[i] = gesture_app(i);
    } else if (g == SAVER) {
        v->photos = photo_frame_source();
        v->every = photo_frame_every();
        v->album = album_count();
        v->scenery = scenery_get();
        snprintf(v->slogan, sizeof(v->slogan), "%s", slogan_get());
    } else if (g == PLACE) {
        read_clock(v);
    } else if (g == DEVICE) {
        int s = sysinfo_uptime();
        v->mem = sysinfo_free_mb();
        v->update_wait = v->update == UPDATE_READY && !updater_free();
        if (s < 3600) snprintf(v->uptime, sizeof(v->uptime), tr("%d phút"), s / 60);
        else if (s < 86400) snprintf(v->uptime, sizeof(v->uptime), tr("%d giờ"), s / 3600);
        else snprintf(v->uptime, sizeof(v->uptime), tr_n("%d ngày", s / 86400), s / 86400);
    }
}

/* ---- trời và nước ---- */

static void rect(lv_layer_t *l, int x1, int y1, int x2, int y2, int radius, uint32_t color)
{
    lv_draw_rect_dsc_t d;
    lv_draw_rect_dsc_init(&d);
    d.bg_color = lv_color_hex(color);
    d.radius = radius;
    lv_area_t a = { x1, y1, x2, y2 };
    lv_draw_rect(l, &d, &a);
}

/* Mặt nước ở y, bên dưới là nước tới đáy màn */
static void water(lv_layer_t *l, int y, int shift, uint32_t color)
{
    lv_draw_image_dsc_t d;
    rect(l, 0, y + WAVE_H / 2, 719, 719, 0, color);
    lv_draw_image_dsc_init(&d);
    d.src = wave_strip();
    d.recolor_opa = LV_OPA_COVER;
    d.recolor = lv_color_hex(color);
    lv_area_t a = { -shift, y - WAVE_H / 2, WAVE_W - 1 - shift, y + WAVE_H / 2 - 1 };
    lv_draw_image(l, &d, &a);
}

uint32_t group_tile(void) { return city_on() ? 0xffffff : land_on() ? land()->tier[6] : GROUP[nav.group].tile; }
uint32_t group_ink(void) { return city_on() ? 0xffffff : land_on() ? land()->ink : GROUP[nav.group].ink; }

static void draw_land(lv_layer_t *l)
{
    const land_t *c = land();
    if (l->_clip_area.y1 <= TOP) {
        land_rect(l, 0, 0, 720, TOP + LAND_EDGE, 0, c->sky[0]);
        land_sun(l, c, 560, TOP, 62);
        land_rain(l, c);
        land_house(l, 494, 28, 77);
    }
    if (shown.nav.group != NONE) { land_tier(l, c, TOP, 0, c->tier[4]); return; }
    for (int i = 0; i < GROUPS; i++) if (l->_clip_area.y2 >= TOP + i * TIER - LAND_EDGE) land_tier(l, c, TOP + i * TIER, i, c->tier[i]);
}

static void draw_city(lv_layer_t *l)
{
    if (shown.nav.group != NONE) return;
    city_pane(l, 24, 120, 672, 8 * GLASS_ROW, 28, 0xffffff, false);
    for (int i = 1; i < GROUPS; i++) city_shade(l, 26, 120 + i * GLASS_ROW, 668, 2, 0xffffff, 15);
}

static void draw(lv_event_t *e)
{
    if (land_on()) { draw_land(lv_event_get_layer(e)); return; }
    if (city_on()) { draw_city(lv_event_get_layer(e)); return; }
    static const struct { int r; uint32_t color; } SUN[] = { { 170, 0x5b3279 }, { 104, 0x8b3c7d }, { 50, 0xff8d5c } };
    lv_layer_t *l = lv_event_get_layer(e);
    if (l->_clip_area.y1 <= TOP) {
        rect(l, 0, 0, 719, TOP + 2, 0, 0x38296b);
        for (int i = 0; i < 3; i++) rect(l, SUN_X - SUN[i].r, TOP - SUN[i].r, SUN_X + SUN[i].r - 1, TOP + SUN[i].r - 1, LV_RADIUS_CIRCLE, SUN[i].color);
        if (boat) {
            lv_draw_image_dsc_t d;
            lv_draw_image_dsc_init(&d);
            d.src = boat;
            d.scale_x = d.scale_y = LV_SCALE_NONE * BOAT / boat->header.w;
            lv_area_t a = { BOAT_X, TOP - 74, BOAT_X + boat->header.w - 1, TOP - 74 + boat->header.h - 1 };
            lv_draw_image(l, &d, &a);
        }
    }
    if (shown.nav.group != NONE) { water(l, TOP, 0, GROUP[shown.nav.group].water); return; }
    for (int i = 0; i < GROUPS; i++) {
        int y = TOP + i * TIER;
        if (l->_clip_area.y2 >= y - WAVE_H) water(l, y, 30 * (i % 2), GROUP[i].water);      /* hai tầng kề nhau lệch nửa bước sóng */
    }
}

/* ---- trượt vào, ra một nhóm ---- */

static void slide_stop(void)
{
    if (slide) lv_obj_delete(slide);          /* xóa luôn hoạt ảnh gắn với nó */
    slide = NULL;
    for (int i = 0; i < 2; i++) {
        if (slide_px[i]) lv_draw_buf_destroy(slide_px[i]);
        slide_px[i] = NULL;
    }
}

static void slide_done(lv_anim_t *a) { (void)a; slide_stop(); }

static void slide_to(void *o, int32_t x)
{
    lv_obj_set_x(lv_obj_get_child(o, 0), x);
    lv_obj_set_x(lv_obj_get_child(o, 1), x + 720);
}

static void title_opa(void *o, int32_t v) { lv_obj_set_style_text_opa(o, (lv_opa_t)v, 0); }

/* Vào sâu thì màn mới đẩy từ phải sang, quay lại thì ngược lại. before: ảnh chụp trước khi dựng màn mới, hàm này lo giải phóng */
static void slide_start(lv_draw_buf_t *before, bool deeper)
{
    lv_draw_buf_t *after = lv_snapshot_take(root_obj, LV_COLOR_FORMAT_XRGB8888);
    slide_px[0] = deeper ? before : after;
    slide_px[1] = deeper ? after : before;
    if (!before || !after) { slide_stop(); return; }
    slide = box(root_obj, 720, 720 - SLIDE_Y, lv_color_black());               /* vẫn nhận chạm, để không bấm nhầm thứ bên dưới */
    lv_obj_set_style_radius(slide, 0, 0);
    lv_obj_set_y(slide, SLIDE_Y);
    for (int i = 0; i < 2; i++) {
        lv_obj_t *img = lv_image_create(slide);
        lv_image_set_src(img, slide_px[i]);
        lv_obj_set_y(img, -SLIDE_Y);
    }
    animate(title, title_opa, 0, 255, SLIDE_MS);
    lv_anim_t a;
    lv_anim_init(&a);
    lv_anim_set_var(&a, slide);
    lv_anim_set_exec_cb(&a, slide_to);
    lv_anim_set_values(&a, deeper ? 0 : -720, deeper ? -720 : 0);
    lv_anim_set_duration(&a, SLIDE_MS);
    lv_anim_set_path_cb(&a, lv_anim_path_ease_out);
    lv_anim_set_completed_cb(&a, slide_done);
    lv_anim_start(&a);
}

/* ---- dựng màn ---- */

void system_refresh(void) { lv_timer_ready(timer); }

static void back(lv_event_t *e)
{
    (void)e;
    if (nav.group == NONE) { screen_back(); return; }
    if (nav.picking != SWIPE_NONE) nav.picking = SWIPE_NONE;
    else if (nav.inner) nav.inner = INNER_NONE;
    else nav.group = NONE;
    system_refresh();
}

static void pick_group(lv_event_t *e)
{
    nav.group = (int)(intptr_t)lv_event_get_user_data(e);
    system_no_clock = false;
    system_refresh();
}

/* Dòng tóm tắt bên phải tên nhóm */
static void summary(int i, char *t, size_t cap)
{
    if (i == NET) snprintf(t, cap, "%s", shown.wifi ? shown.ssid : tr("Chưa kết nối"));
    else if (i == SOUND && shown.speaker >= 0) snprintf(t, cap, "%s", speaker_at(shown.speaker)->name);
    else if (i == SOUND) snprintf(t, cap, "%d%%", shown.volume);
    else if (i == VOICE) snprintf(t, cap, shown.wake ? tr("Gọi bằng \"%s\"") : tr("Đã tắt \"%s\""), WAKE_WORD);
    else if (i == QUIET && shown.quiet) snprintf(t, cap, tr("Đến %s"), shown.until);
    else if (i == QUIET && shown.nightly) hours_name(shown.from, shown.to, t, cap);
    else if (i == QUIET) snprintf(t, cap, "%s", tr("Tắt"));
    else if (i == SCREEN) snprintf(t, cap, tr("Sáng %d%%"), shown.bright);
    else if (i == SAVER && !shown.idle) snprintf(t, cap, "%s", tr("Luôn sáng"));
    else if (i == SAVER) { snprintf(t, cap, "%s", tr("Nghỉ sau ")); idle_name(shown.idle, t + strlen(t), cap - strlen(t)); }
    else if (i == PLACE) snprintf(t, cap, "%s", shown.place[0] ? shown.place : tr("Chưa chọn"));
    else if (shown.update == UPDATE_READY) snprintf(t, cap, "%s", tr("Có bản mới"));
    else snprintf(t, cap, "%s%s", tr("Bản "), FIRMWARE_VERSION);
}

static void build_tier(lv_obj_t *page, int i)
{
    char t[80];
    bool city = city_on();
    int h = city ? GLASS_ROW : TIER, left = city ? 26 : 0, right = city ? 670 : 690;
    lv_obj_t *o = box(page, 720, h, lv_color_black());
    lv_obj_set_style_bg_opa(o, 0, 0);
    lv_obj_set_y(o, (city ? 120 : TOP) + i * h);
    lv_obj_set_style_text_color(o, lv_color_hex(city ? 0xffffff : land_on() ? land_ink(land(), i) : GROUP[i].ink), 0);
    lv_obj_set_style_opa(o, LV_OPA_60, LV_STATE_PRESSED);
    lv_obj_add_event_cb(o, pick_group, LV_EVENT_CLICKED, (void *)(intptr_t)i);
    lv_obj_t *icon = lbl(o, icon_font(40), city_glow(GLOW[i]), left + 30, h / 2 - 17, icon_utf8(GROUP[i].icon));
    if (!city) ink(icon);
    lv_obj_t *name = ink(text_at(o, fonts_make(34), C_TEXT, left + 92, h / 2 + 14, tr(GROUP[i].name)));
    lv_obj_update_layout(name);
    int x = left + 92 + lv_obj_get_width(name) + 20;
    summary(i, t, sizeof(t));
    lv_obj_t *l = ink(text_at(o, FONT_BODY, C_TEXT, x, h / 2 + 11, t));
    lv_label_set_long_mode(l, LV_LABEL_LONG_DOT);
    lv_obj_set_size(l, right - x, FONT_BODY->line_height);
    squeeze(l, right - x);
    lv_obj_set_style_text_align(l, LV_TEXT_ALIGN_RIGHT, 0);
    lv_obj_set_style_text_opa(l, 217, 0);
}

static void build(void)
{
    group_clear();
    lv_obj_clean(root_obj);
    mic_btn = NULL;
    if (shown.power == POWER_LEAVING) {
        stage_sail(root_obj, setup_sail2_data, setup_sail2_size, 0x221a45, 0xff8d5c, tr("Hẹn gặp lại"),
                   system_erasing ? tr("Đang xóa cài đặt và khởi động lại") : tr("Đang khởi động lại"));
        return;
    }
    if (city_on()) city_back(root_obj, CITY);
    lv_obj_t *page = box(root_obj, 720, 720, lv_color_black());
    lv_obj_set_style_radius(page, 0, 0);
    lv_obj_set_style_bg_opa(page, 0, 0);
    lv_obj_set_style_text_color(page, lv_color_hex(city_on() ? 0xffffff : land_on() ? land()->ink : CREAM), 0);
    lv_obj_add_event_cb(page, draw, LV_EVENT_DRAW_MAIN, NULL);
    header_btn(page, 8, 8, "chevron-left", back);
    static const char *const INNER[] = { [INNER_PHOTOS] = "Ảnh màn chờ", [INNER_SWIPES] = "Vuốt 2 ngón", [INNER_THEME] = "Cảnh nền" };
    const char *name = nav.group == NONE ? "Cài đặt" : nav.inner ? INNER[nav.inner] : GROUP[nav.group].name;
    title = squeeze(ink(text_at(page, fonts_make(36), C_TEXT, 92, 63, nav.picking != SWIPE_NONE ? swipe_name(nav.picking) : tr(name))), BOAT_X - 98);
    mic_btn = wake_mic(page, 624);
    lv_obj_set_y(mic_btn, 8);
    if (nav.group == NONE) { for (int i = 0; i < GROUPS; i++) build_tier(page, i); return; }
    lv_obj_t *in = box(page, 720, 720, lv_color_black());            /* lớp trong suốt, để chữ lấy màu của nhóm */
    lv_obj_set_style_bg_opa(in, 0, 0);
    lv_obj_remove_flag(in, LV_OBJ_FLAG_CLICKABLE);
    lv_obj_set_style_text_color(in, lv_color_hex(group_ink()), 0);
    group_build(in);
}

static int depth(const nav_t *n) { return n->group == NONE ? 0 : 1 + (n->inner != INNER_NONE) + (n->picking != SWIPE_NONE); }

static void tick(lv_timer_t *t)
{
    (void)t;
    if (slide) return;
    view_t v;
    read_view(&v);
    if (mic_btn) wake_mic_update(mic_btn);
    if (!finger_down()) group_update();
    if (!memcmp(&v, &shown, sizeof(v)) || (finger_down() && v.power != POWER_LEAVING)) return;
    int from = depth(&shown.nav), to = depth(&v.nav);
    lv_draw_buf_t *before = from != to && v.power != POWER_LEAVING ? lv_snapshot_take(root_obj, LV_COLOR_FORMAT_XRGB8888) : NULL;
    shown = v;
    build();
    if (before) slide_start(before, to > from);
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
    slide_stop();
    group_clear();
    if (boat) lv_draw_buf_destroy(boat);
}

const screen_t screen_system = { .create = create, .destroy = destroy, .ring = { 0x2b70ab, 0x8fd3ff } };

void system_open(void)
{
    nav = (nav_t){ NONE, INNER_NONE, SWIPE_NONE };
    screen_open(&screen_system);
}
