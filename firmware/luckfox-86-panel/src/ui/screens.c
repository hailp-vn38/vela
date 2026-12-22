#include "screens.h"
#include "sysinfo.h"
#include "voice.h"
#include "widgets.h"
#include <time.h>

static lv_obj_t *root, *title_lbl, *time_lbl, *wifi_lbl, *nav_lbl;
static const screen_t *current;

static void open_async(void *next)
{
    if (current && current->destroy) current->destroy();
    lv_obj_clean(root);
    current = next;
    lv_label_set_text(title_lbl, current->title ? current->title : "");
    lv_label_set_text(nav_lbl, current->title ? LV_SYMBOL_LEFT : LV_SYMBOL_SETTINGS);
    current->create(root);
}

/* Đổi màn sau khi sự kiện hiện tại xong: nút đang bấm có thể nằm trên màn sắp bị xóa */
void screen_open(const screen_t *s) { lv_async_call(open_async, (void *)s); }

static void nav_click(lv_event_t *e)
{
    (void)e;
    if (!current->title) screen_open(&screen_settings);
    else screen_open(current == &screen_settings ? &screen_chat : &screen_settings);
}

static void status_tick(lv_timer_t *t)
{
    (void)t;
    time_t now = time(NULL);
    struct tm tm;
    localtime_r(&now, &tm);
    if (tm.tm_year + 1900 < 2024) lv_label_set_text(time_lbl, "--:--");      /* chưa có giờ NTP/RTC */
    else lv_label_set_text_fmt(time_lbl, "%02d:%02d", tm.tm_hour, tm.tm_min);
    lv_obj_set_style_text_color(wifi_lbl, sysinfo_wifi_level() < 0 ? lv_color_hex(0x4b5268) : C_TEXT, 0);
}

/* Phiên bắt đầu bằng từ đánh thức lúc đang ở màn chờ hoặc màn khác: hiện màn hội thoại */
static void voice_tick(lv_timer_t *t)
{
    (void)t;
    static bool was_idle = true;
    bool idle = voice_get(NULL, 0) == VOICE_IDLE;
    if (was_idle && !idle) {
        screensaver_hide();
        if (current != &screen_chat) screen_open(&screen_chat);
    }
    was_idle = idle;
}

static void statusbar_create(void)
{
    lv_obj_t *bar = box(lv_layer_top(), 720, STATUS_H, C_PANEL);
    lv_obj_set_style_radius(bar, 0, 0);
    wifi_lbl = lbl(bar, &lv_font_montserrat_28, C_TEXT, 0, 0, LV_SYMBOL_WIFI);
    lv_obj_align(wifi_lbl, LV_ALIGN_LEFT_MID, 20, 0);
    time_lbl = lbl(bar, FONT_TITLE, C_TEXT, 0, 0, "");
    lv_obj_align(time_lbl, LV_ALIGN_LEFT_MID, 78, 0);
    title_lbl = lbl(bar, FONT_BODY, C_ACCENT, 0, 0, "");
    lv_obj_align(title_lbl, LV_ALIGN_CENTER, 0, 0);
    lv_obj_t *nav = box(bar, 96, 44, C_PANEL2);
    lv_obj_align(nav, LV_ALIGN_RIGHT_MID, -10, 0);
    lv_obj_add_flag(nav, LV_OBJ_FLAG_CLICKABLE);
    lv_obj_set_style_bg_color(nav, C_LINE, LV_STATE_PRESSED);
    lv_obj_add_event_cb(nav, nav_click, LV_EVENT_CLICKED, NULL);
    nav_lbl = lbl(nav, &lv_font_montserrat_28, C_TEXT, 0, 0, "");
    lv_obj_center(nav_lbl);
    status_tick(NULL);
    lv_timer_create(status_tick, 1000, NULL);
}

void screens_init(void)
{
    lv_obj_t *scr = lv_screen_active();
    lv_obj_set_style_bg_color(scr, C_BG, 0);
    lv_obj_remove_flag(scr, LV_OBJ_FLAG_SCROLLABLE);
    root = lv_obj_create(scr);
    lv_obj_remove_style_all(root);
    lv_obj_set_size(root, 720, 720);
    lv_obj_remove_flag(root, LV_OBJ_FLAG_SCROLLABLE);
    statusbar_create();
    open_async((void *)&screen_chat);
    lv_timer_create(voice_tick, 100, NULL);
}
