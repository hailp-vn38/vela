/* Kéo thanh thì đổi ngay; thả tay mới ghi file (tránh ghi eMMC liên tục) */
#include "backlight.h"
#include "device.h"
#include "screens.h"
#include "speaker.h"
#include "sysinfo.h"
#include "voice.h"
#include "wake_word.h"
#include "widgets.h"

typedef struct { lv_obj_t *value; void (*apply)(int v, bool save); void (*show)(lv_obj_t *l, int v); int step; } setting_t;

static void show_pct(lv_obj_t *l, int v) { lv_label_set_text_fmt(l, "%d%%", v); }
static void show_seconds(lv_obj_t *l, int v)
{
    if (v < 60) lv_label_set_text_fmt(l, "%d giây", v);
    else if (v % 60) lv_label_set_text_fmt(l, "%d phút %d", v / 60, v % 60);
    else lv_label_set_text_fmt(l, "%d phút", v / 60);
}
static void apply_idle(int v, bool save) { if (save) screensaver_set_idle(v); }

static setting_t volume = { .apply = speaker_set_volume, .show = show_pct, .step = 5 };
static setting_t bright = { .apply = backlight_set, .show = show_pct, .step = 1 };
static setting_t idle   = { .apply = apply_idle, .show = show_seconds, .step = 15 };

static void slide(lv_event_t *e)
{
    setting_t *s = lv_event_get_user_data(e);
    int v = (int)lv_slider_get_value(lv_event_get_target(e)) * s->step;
    s->show(s->value, v);
    s->apply(v, lv_event_get_code(e) == LV_EVENT_RELEASED);
}

static void slider_card(lv_obj_t *col, setting_t *s, const char *name, uint32_t color, int min, int max, int val)
{
    lv_obj_t *c = box(col, 680, 118, C_PANEL);
    lbl(c, FONT_BODY, C_TEXT, 28, 18, name);
    s->value = lbl(c, FONT_BODY, lv_color_hex(color), 0, 0, "");
    lv_obj_align(s->value, LV_ALIGN_TOP_RIGHT, -28, 18);
    s->show(s->value, val);
    lv_obj_t *sl = lv_slider_create(c);
    lv_obj_set_size(sl, 624, 16);
    lv_obj_set_pos(sl, 28, 74);
    lv_slider_set_range(sl, min / s->step, max / s->step);
    lv_slider_set_value(sl, val / s->step, LV_ANIM_OFF);
    lv_obj_set_style_bg_color(sl, C_LINE, 0);
    lv_obj_set_style_bg_opa(sl, LV_OPA_COVER, 0);
    lv_obj_set_style_bg_color(sl, lv_color_hex(color), LV_PART_INDICATOR);
    lv_obj_set_style_bg_color(sl, lv_color_white(), LV_PART_KNOB);
    lv_obj_set_style_pad_all(sl, 12, LV_PART_KNOB);
    lv_obj_set_ext_click_area(sl, 24);
    lv_obj_add_event_cb(sl, slide, LV_EVENT_VALUE_CHANGED, s);
    lv_obj_add_event_cb(sl, slide, LV_EVENT_RELEASED, s);
}

static void toggle_wake(lv_event_t *e) { voice_set_wake(lv_obj_has_state(lv_event_get_target(e), LV_STATE_CHECKED)); }

static void wake_row(lv_obj_t *col)
{
    lv_obj_t *r = box(col, 680, 84, C_PANEL);
    lbl(r, FONT_BODY, C_TEXT, 28, 26, "Đánh thức bằng \"" WAKE_WORD "\"");
    lv_obj_t *sw = lv_switch_create(r);
    lv_obj_set_size(sw, 88, 48);
    lv_obj_align(sw, LV_ALIGN_RIGHT_MID, -28, 0);
    lv_obj_set_style_bg_color(sw, C_LINE, 0);
    lv_obj_set_style_bg_color(sw, lv_color_hex(0x4ade80), LV_PART_INDICATOR | LV_STATE_CHECKED);
    lv_obj_set_ext_click_area(sw, 18);
    if (voice_wake_enabled()) lv_obj_add_state(sw, LV_STATE_CHECKED);
    lv_obj_add_event_cb(sw, toggle_wake, LV_EVENT_VALUE_CHANGED, NULL);
}

static void open_row(lv_event_t *e) { screen_open(lv_event_get_user_data(e)); }

static void link_row(lv_obj_t *col, const char *name, const char *value, const screen_t *to)
{
    lv_obj_t *r = box(col, 680, 72, C_PANEL);
    lbl(r, FONT_BODY, C_TEXT, 28, 20, name);
    lv_obj_t *v = lbl(r, FONT_SMALL, C_DIM, 180, 23, value);
    lv_obj_set_width(v, 430);
    lv_label_set_long_mode(v, LV_LABEL_LONG_DOT);
    lv_obj_set_style_text_align(v, LV_TEXT_ALIGN_RIGHT, 0);
    if (!to) return;
    lbl(r, icon_font(36), C_DIM, 630, 18, icon_utf8("chevron-right"));
    lv_obj_add_flag(r, LV_OBJ_FLAG_CLICKABLE);
    lv_obj_set_style_bg_color(r, C_PANEL2, LV_STATE_PRESSED);
    lv_obj_add_event_cb(r, open_row, LV_EVENT_CLICKED, (void *)to);
}

static void create(lv_obj_t *root)
{
    lv_obj_t *col = lv_obj_create(root);
    lv_obj_remove_style_all(col);
    lv_obj_set_pos(col, 0, STATUS_H);
    lv_obj_set_size(col, 720, 720 - STATUS_H);
    lv_obj_set_style_pad_all(col, 16, 0);
    lv_obj_set_style_pad_row(col, 10, 0);
    lv_obj_set_flex_flow(col, LV_FLEX_FLOW_COLUMN);
    lv_obj_set_flex_align(col, LV_FLEX_ALIGN_START, LV_FLEX_ALIGN_CENTER, LV_FLEX_ALIGN_CENTER);
    lv_obj_set_scroll_dir(col, LV_DIR_VER);

    char ssid[64], server[SERVER_MAX];
    if (!sysinfo_wifi_link(ssid, sizeof(ssid), NULL, NULL)) lv_strcpy(ssid, "Chưa kết nối");
    server_address(server, sizeof(server));
    slider_card(col, &volume, "Âm lượng", 0x38bdf8, 0, 100, speaker_volume());
    slider_card(col, &bright, "Độ sáng màn hình", 0xfbbf24, BACKLIGHT_MIN, 100, backlight_get());
    slider_card(col, &idle, "Hiện màn chờ sau", 0x4ade80, 15, 300, screensaver_idle());
    wake_row(col);
    link_row(col, "Wi-Fi", ssid, &screen_wifi);
    link_row(col, "Server", server[0] ? server : "Chưa đặt", &screen_server);
    link_row(col, "Device ID", device_id(), NULL);
    link_row(col, "Phiên bản", FIRMWARE_VERSION, NULL);
}

const screen_t screen_settings = { .title = "Cài đặt", .create = create };
