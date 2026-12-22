/* Màn chờ: đồng hồ trên nền đen, giảm độ sáng. Chạm để thoát; lần chạm đó không lọt xuống màn bên dưới. */
#include "backlight.h"
#include "screens.h"
#include "storage.h"
#include "widgets.h"
#include <time.h>

#define SAVER_BRIGHTNESS 30

static int idle_s;
static lv_obj_t *cover, *clock_lbl, *date_lbl;

int screensaver_idle(void) { return idle_s; }
void screensaver_set_idle(int s) { idle_s = s; store_set_int("idle_seconds", s); }

static void draw_time(void)
{
    static const char *const DAY[] = { "Chủ nhật", "Thứ hai", "Thứ ba", "Thứ tư", "Thứ năm", "Thứ sáu", "Thứ bảy" };
    time_t now = time(NULL);
    struct tm tm;
    localtime_r(&now, &tm);
    lv_label_set_text_fmt(clock_lbl, "%02d:%02d", tm.tm_hour, tm.tm_min);
    lv_label_set_text_fmt(date_lbl, "%s, %d tháng %d", DAY[tm.tm_wday], tm.tm_mday, tm.tm_mon + 1);
}

void screensaver_hide(void)
{
    lv_obj_add_flag(cover, LV_OBJ_FLAG_HIDDEN);
    backlight_apply(backlight_get());
}
static void hide(lv_event_t *e) { (void)e; screensaver_hide(); }

static void tick(lv_timer_t *t)
{
    (void)t;
    if (!lv_obj_has_flag(cover, LV_OBJ_FLAG_HIDDEN)) { draw_time(); return; }
    if (lv_display_get_inactive_time(NULL) < (uint32_t)idle_s * 1000) return;
    draw_time();
    lv_obj_remove_flag(cover, LV_OBJ_FLAG_HIDDEN);
    int b = backlight_get();
    backlight_apply(b < SAVER_BRIGHTNESS ? b : SAVER_BRIGHTNESS);
}

void screensaver_init(void)
{
    idle_s = store_get_int("idle_seconds", 60);
    if (idle_s < 15 || idle_s > 300) idle_s = 60;
    cover = box(lv_layer_top(), 720, 720, lv_color_black());
    lv_obj_set_style_radius(cover, 0, 0);
    lv_obj_add_flag(cover, LV_OBJ_FLAG_CLICKABLE | LV_OBJ_FLAG_HIDDEN);
    lv_obj_add_event_cb(cover, hide, LV_EVENT_CLICKED, NULL);
    clock_lbl = lbl(cover, fonts_make(170), C_TEXT, 0, 0, "");
    lv_obj_align(clock_lbl, LV_ALIGN_CENTER, 0, -40);
    date_lbl = lbl(cover, FONT_BIG, C_DIM, 0, 0, "");
    lv_obj_align(date_lbl, LV_ALIGN_CENTER, 0, 90);
    lv_timer_create(tick, 500, NULL);
}
