/* Ba màn vuốt ngang (home.h): phố ứng dụng ở apps.c, màn ghim ở pins.c, còn lại là màn chính: cảnh nền đổi theo giờ và thời tiết, giờ lớn, các ô nhạc / lời nhắc / hẹn giờ.
 * Thiết kế: docs/giao-dien.md. Lúc thoại, lớp thoại (talk.c) nổi lên trên và khu ô tạm ẩn. */
#include "fault.h"
#include "apps.h"
#include "gauge.h"
#include "home.h"
#include "home_data.h"
#include "lang.h"
#include "lunar.h"
#include "pano.h"
#include "pins.h"
#include "quiet.h"
#include "screens.h"
#include "tiles.h"
#include "voice.h"
#include "widgets.h"
#include "wifi.h"
#include <string.h>

home_data_t home_data;

static lv_obj_t *moon, *wifi_icon, *wifi_name, *temp_lbl, *sky_lbl, *mic_btn, *time_lbl, *date_lbl, *lunar_lbl;
static lv_obj_t *track, *dot[3];
static lv_timer_t *timer;
static int page = PAGE_HOME;                  /* nhớ lại khi mở màn khác rồi quay về */

void home_day(const struct tm *tm, char *out, size_t cap)
{
    static const char *const DAY[] = { "Chủ nhật", "Thứ hai", "Thứ ba", "Thứ tư", "Thứ năm", "Thứ sáu", "Thứ bảy" };
    if (lang_get() == LANG_EN) lv_snprintf(out, cap, "%s, %d %.3s", tr(DAY[tm->tm_wday]), tm->tm_mday, month_en(tm->tm_mon + 1));
    else lv_snprintf(out, cap, "%s, %d tháng %d", DAY[tm->tm_wday], tm->tm_mday, tm->tm_mon + 1);
}

static void update_clock(lv_obj_t *root)
{
    time_t now = time(NULL);
    struct tm tm;
    char text[48];
    localtime_r(&now, &tm);
    bool known = tm.tm_year + 1900 >= 2024;                          /* chưa có giờ NTP/RTC thì để trống */
    bool ahead = home_data.forecast.on;                              /* đang trả lời thời tiết: cả màn là dự báo */
    if (ahead) lv_snprintf(text, sizeof(text), "%d°", home_data.forecast.temp);
    else lv_snprintf(text, sizeof(text), "%02d:%02d", tm.tm_hour, tm.tm_min);
    set_text(time_lbl, known || ahead ? text : "--:--");
    home_day(&tm, text, sizeof(text));
    const char *day = ahead ? home_data.forecast.text : known ? text : "";
    bool changed = strcmp(lv_label_get_text(date_lbl), day) != 0;
    if (changed) {
        lv_label_set_text(date_lbl, day);
        use_font(date_lbl, FONT_TITLE);
        squeeze(date_lbl, ahead ? 640 : 330);           /* chừa chỗ cho ngày âm trước mặt trời */
    }
    date_t l = day_lunar(day_number(tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday));
    lv_snprintf(text, sizeof(text), tr("%d/%d âm"), l.d, l.m);
    set_text(lunar_lbl, known && !ahead ? text : "");
    if (changed) {
        lv_obj_update_layout(date_lbl);
        use_font(lunar_lbl, FONT_BODY);
        squeeze(lunar_lbl, 424 - lv_obj_get_width(date_lbl));
    }
    lv_obj_align_to(lunar_lbl, date_lbl, LV_ALIGN_OUT_RIGHT_BOTTOM, 14, -2);

    sky_t sky = ahead ? home_data.forecast.sky : home_data.weather.on ? home_data.weather.sky : SKY_CLEAR;
    scene_t s = scene_for(known && !ahead ? tm.tm_hour : 12, sky);
    scene_set(s, sky == SKY_RAIN);
    pano_set(s);
    apps_ledge(pano_ledge());
    gauge_volume.back = gauge_bright.back = pano_column();
    if (!lv_color_eq(lv_obj_get_style_text_color(root, 0), scene_ink(s))) lv_obj_set_style_text_color(root, scene_ink(s), 0);
}

static void update_header(void)
{
    char text[64];
    bool wifi = wifi_link(text, sizeof(text), NULL);
    set_text(wifi_icon, icon_utf8(wifi ? "wifi" : "wifi-off"));
    bool quiet = quiet_on();                  /* mặt trăng đứng đầu, đẩy Wi-Fi sang phải */
    show(moon, quiet);
    lv_obj_set_x(wifi_icon, quiet ? 88 : 40);
    lv_obj_set_x(wifi_name, quiet ? 134 : 86);
    lv_obj_set_width(wifi_name, quiet ? 182 : 230);
    set_text(wifi_name, wifi ? text : tr("Chưa có mạng"));

    bool mic = wake_mic_update(mic_btn), ahead = home_data.forecast.on;
    show(temp_lbl, home_data.weather.on && !ahead);
    show(sky_lbl, home_data.weather.on || ahead);
    if (!home_data.weather.on && !ahead) return;
    set_text(sky_lbl, ahead ? home_data.forecast.day : home_data.weather.text);
    lv_snprintf(text, sizeof(text), "%d°", home_data.weather.temp);
    set_text(temp_lbl, text);
    lv_obj_update_layout(sky_lbl);
    int right = mic ? 616 : 680, sky_w = lv_obj_get_width(sky_lbl);
    lv_obj_set_x(sky_lbl, right - sky_w);
    lv_obj_set_x(temp_lbl, right - sky_w - 10 - lv_obj_get_width(temp_lbl));
}

static void tick(lv_timer_t *t)
{
    static uint32_t last;
    static bool ahead;
    bool talking = voice_get(NULL, 0) != VOICE_IDLE || fault_active();
    if (!t || lv_tick_elaps(last) >= 500 || ahead != home_data.forecast.on) {
        ahead = home_data.forecast.on;
        last = lv_tick_get();
        update_clock(lv_obj_get_parent(time_lbl));
        update_header();
    }
    bool any = tiles_update();
    tiles_show(!talking);
    scene_cover(any && !talking);
    apps_update();
    pins_update();
}

static void open_weather(lv_event_t *e) { (void)e; weather_open(); }
static void open_calendar(lv_event_t *e) { (void)e; if (!home_data.forecast.on) screen_open(&screen_calendar); }

/* ---- khung vuốt ---- */

static void mark_page(void)
{
    for (int i = 0; i < 3; i++) {
        lv_obj_set_width(dot[i], i == page ? 26 : 8);
        lv_obj_set_style_bg_opa(dot[i], i == page ? 242 : 89, 0);
    }
}

static void scrolled(lv_event_t *e)
{
    (void)e;
    int now = LV_CLAMP(0, (lv_obj_get_scroll_x(track) + 360) / 720, 2);
    if (now == page) return;
    page = now;
    mark_page();
}

void home_show(int p)
{
    if (screen_is(&screen_home)) { lv_obj_scroll_to_x(track, 720 * p, LV_ANIM_ON); return; }
    page = p;
    screen_open(&screen_home);
}

bool home_main(void) { return screen_is(&screen_home) && page == PAGE_HOME; }

static lv_obj_t *add_page(int i)
{
    lv_obj_t *p = lv_obj_create(track);
    lv_obj_remove_style_all(p);
    lv_obj_set_size(p, 720, 720);
    lv_obj_set_x(p, 720 * i);
    lv_obj_remove_flag(p, LV_OBJ_FLAG_SCROLLABLE);
    return p;
}

static void create_track(lv_obj_t *screen)
{
    track = lv_obj_create(screen);
    lv_obj_remove_style_all(track);
    lv_obj_set_size(track, 720, 720);
    lv_obj_set_scroll_dir(track, LV_DIR_HOR);
    lv_obj_set_scroll_snap_x(track, LV_SCROLL_SNAP_START);
    lv_obj_add_flag(track, LV_OBJ_FLAG_SCROLL_ONE);
    lv_obj_set_scrollbar_mode(track, LV_SCROLLBAR_MODE_OFF);
    lv_obj_t *dots = lv_obj_create(screen);
    lv_obj_remove_style_all(dots);
    lv_obj_set_size(dots, 720, 8);
    lv_obj_set_y(dots, 704);
    lv_obj_remove_flag(dots, LV_OBJ_FLAG_CLICKABLE | LV_OBJ_FLAG_SCROLLABLE);
    lv_obj_set_flex_flow(dots, LV_FLEX_FLOW_ROW);
    lv_obj_set_flex_align(dots, LV_FLEX_ALIGN_CENTER, LV_FLEX_ALIGN_CENTER, LV_FLEX_ALIGN_CENTER);
    lv_obj_set_style_pad_column(dots, 10, 0);
    for (int i = 0; i < 3; i++) {
        dot[i] = box(dots, 8, 8, lv_color_hex(0xfff3e2));
        lv_obj_set_style_radius(dot[i], 4, 0);
    }
    mark_page();
}

static void create(lv_obj_t *screen)
{
    create_track(screen);
    lv_obj_t *left = add_page(PAGE_PINS), *root = add_page(PAGE_HOME), *right = add_page(PAGE_APPS);
    pano_create(left, right);
    pins_create(left);
    apps_create(right);
    scene_create(root);
    moon = ink(lbl(root, icon_font(34), C_TEXT, 40, 20, icon_utf8("moon-waning-crescent")));
    wifi_icon = ink(lbl(root, icon_font(34), C_TEXT, 40, 20, ""));
    wifi_name = ink(text_at(root, FONT_BODY, C_TEXT, 86, 46, ""));
    lv_label_set_long_mode(wifi_name, LV_LABEL_LONG_DOT);
    lv_obj_set_size(wifi_name, 230, FONT_BODY->line_height);
    temp_lbl = ink(text_at(root, fonts_make(42), C_TEXT, 0, 56, ""));
    sky_lbl = ink(text_at(root, FONT_BODY, C_TEXT, 0, 52, ""));
    date_lbl = ink(text_at(root, FONT_TITLE, C_TEXT, 40, 304, ""));
    lunar_lbl = ink(text_at(root, FONT_BODY, C_TEXT, 0, 304, ""));
    lv_obj_set_style_text_opa(lunar_lbl, 217, 0);
    lv_obj_t *part[] = { temp_lbl, sky_lbl, date_lbl, lunar_lbl };
    for (int i = 0; i < 4; i++) {             /* chạm nhiệt độ hoặc mô tả để mở màn thời tiết, chạm ngày để mở lịch */
        lv_obj_add_flag(part[i], LV_OBJ_FLAG_CLICKABLE);
        lv_obj_set_ext_click_area(part[i], 20);
        lv_obj_add_event_cb(part[i], i < 2 ? open_weather : open_calendar, LV_EVENT_CLICKED, NULL);
    }
    mic_btn = wake_mic(root, 624);
    time_lbl = ink(text_at(root, fonts_make(206), C_TEXT, 32, 246, ""));
    lv_obj_set_style_text_letter_space(time_lbl, -9, 0);
    tiles_create(root);
    lv_obj_update_layout(track);
    lv_obj_scroll_to_x(track, 720 * page, LV_ANIM_OFF);
    lv_obj_add_event_cb(track, scrolled, LV_EVENT_SCROLL, NULL);
    tick(NULL);
    timer = lv_timer_create(tick, 100, NULL);
}

static void destroy(void)
{
    lv_timer_delete(timer);
    tiles_destroy();
    scene_destroy();
}

const screen_t screen_home = { .create = create, .destroy = destroy };
