/* Bản tin buổi sáng: mở khi tắt báo thức, server đọc lời của briefing.c. Orb và phụ đề của lớp thoại nằm trên mặt biển ở đáy.
 * Không gọi được server thì vẫn còn chữ. Chạm, hoặc yên một phút, thì về màn chính */
#include "briefing.h"
#include "city.h"
#include "forecast.h"
#include "home.h"
#include "land.h"
#include "lang.h"
#include "reminder.h"
#include "screens.h"
#include "skin.h"
#include "voice.h"
#include "widgets.h"

#define SEA 548
#define LEAVE_MS 60000
#define TIER 336                              /* thửa ruộng đầu tiên, cũng là chỗ ô kính */
#define TIER_H 62

static lv_timer_t *timer;
static uint32_t quiet_at;
static lv_color_t text_ink;
static int rows;                              /* số dòng lời nhắc */
static bool unsaid;                           /* chưa nhờ đọc được: đang có phiên thoại, ví dụ mở bằng giọng nói */

static void leave(lv_event_t *e) { (void)e; home_show(PAGE_HOME); }

static void say(void)
{
    if (!unsaid || voice_get(NULL, 0) != VOICE_IDLE) return;
    char place[64], text[1024];                 /* server nhận tối đa 1024 ký tự */
    int hour;
    const wx_t *w = forecast_get(&hour);
    if (!forecast_place(place, sizeof(place))) w = NULL;
    briefing_text(time(NULL), place, w, w ? hour : 0, text, sizeof(text));
    unsaid = !voice_speak(text);
}

static void tick(lv_timer_t *t)
{
    (void)t;
    say();
    if (voice_get(NULL, 0) != VOICE_IDLE) quiet_at = lv_tick_get();
    else if (lv_tick_elaps(quiet_at) >= LEAVE_MS) home_show(PAGE_HOME);
}

static lv_obj_t *line(lv_obj_t *root, const lv_font_t *f, int x, int baseline, const char *text)
{
    lv_obj_t *l = text_at(root, f, text_ink, x, baseline, text);
    lv_label_set_long_mode(l, LV_LABEL_LONG_DOT);
    lv_obj_set_size(l, 684 - x, f->line_height);
    squeeze(l, 684 - x);
    return l;
}

static void weather(lv_obj_t *root)
{
    char place[64], text[160];
    int hour;
    const wx_t *w = forecast_get(&hour);
    if (!w || hour / 24 >= w->days || !forecast_place(place, sizeof(place))) {
        line(root, FONT_TITLE, 36, 256, tr("Chưa có dự báo thời tiết"));
        return;
    }
    const wx_day_t *d = &w->day[hour / 24];
    lbl(root, icon_font(76), theme_get() == THEME_BAY ? lv_color_hex(0x9a4a14) : text_ink, 32, 176, icon_utf8(forecast_icon(w->hour[hour].kind, forecast_night(w, hour))));
    lv_snprintf(text, sizeof(text), "%d°", w->hour[hour].temp);
    line(root, fonts_make(96), 128, 248, text);
    lv_snprintf(text, sizeof(text), tr("%s, %d đến %d°"), place, d->low, d->high);
    line(root, FONT_TITLE, 296, 224, text);
    weather_summary(w, hour, false, text, sizeof(text));
    line(root, FONT_TITLE, 36, 304, text);
}

static uint32_t row_color(const land_t *c, int i) { return i == 2 ? c->water : c->tier[i * 2]; }

static void draw_back(lv_event_t *e)
{
    lv_layer_t *l = lv_event_get_layer(e);
    if (city_on()) {
        city_pane(l, 24, TIER - 4, 672, rows * TIER_H + 6, 28, 0xffc15a, false);
        for (int i = 1; i < rows; i++) city_shade(l, 26, TIER + i * TIER_H, 668, 2, 0xffffff, 15);
        city_shade(l, 0, SEA, 720, 720 - SEA, 0x0f1626, 80);
        city_shade(l, 0, SEA - 1, 720, 2, 0xffffff, 40);
        return;
    }
    const land_t *c = land_of(scene_morning());
    land_sun(l, c, 616, 96, 72);
    land_rain(l, c);
    for (int i = 0; i < rows; i++) land_tier(l, c, TIER + i * TIER_H, i, row_color(c, i));
    land_tier(l, c, 522, 1, c->tier[7]);
}

static void create(lv_obj_t *root)
{
    char a[64], b[160];
    int work[BRIEFING_WORK];
    time_t now = time(NULL);
    int n = briefing_work(now, work), top = 372, step = 44, x = 36;
    bool bay = theme_get() == THEME_BAY;
    const land_t *c = land_of(scene_morning());
    if (!bay) { top = TIER + 44; step = TIER_H; }
    if (city_on()) { x = 50; top = TIER + 39; }
    rows = LV_CLAMP(1, n, BRIEFING_WORK);
    text_ink = lv_color_hex(skin_pick(0x1a1530, c->ink, 0xffffff));
    lv_obj_t *sky = box(root, 720, 720, lv_color_hex(land_on() ? c->sky[0] : 0xffd98a)), *sea = box(root, 720, 720 - SEA, lv_color_hex(0x1a1438));
    lv_obj_set_style_radius(sky, 0, 0);
    lv_obj_set_style_radius(sea, 0, 0);
    lv_obj_set_pos(sea, 0, SEA);
    lv_obj_remove_flag(sea, LV_OBJ_FLAG_CLICKABLE);
    lv_obj_add_event_cb(sky, leave, LV_EVENT_CLICKED, NULL);
    if (!bay) {
        show(sea, false);
        lv_obj_add_event_cb(sky, draw_back, LV_EVENT_DRAW_MAIN_END, NULL);
    }
    if (city_on()) {
        lv_obj_set_style_bg_opa(sky, 0, 0);
        city_back(root, (city_t){ .clear = 720, .dim = 36, .at = scene_morning() });
        city_frost(24, TIER - 4, 672, rows * TIER_H + 6, 28);
    }

    briefing_day(now, a, sizeof(a), b, sizeof(b));
    line(sky, fonts_make(56), 36, 84, a);
    line(sky, FONT_TITLE, 38, 134, b);
    weather(sky);
    if (land_on()) text_ink = lv_color_hex(LAND_DARK);
    if (!n) line(sky, FONT_TITLE, x, top, tr("Hôm nay không có lời nhắc"));
    for (int i = 0; i < n && i < BRIEFING_WORK; i++) {
        reminder_clock(reminder[work[i]].at, a, sizeof(a));
        lv_obj_t *at = line(sky, FONT_TITLE, x, top + step * i, a);
        if (city_on()) lv_obj_set_style_text_color(at, lv_color_hex(0xffd48a), 0);
        line(sky, FONT_TITLE, x + text_px(30) * 104 / 30, top + step * i, reminder[work[i]].text);
    }
    quiet_at = lv_tick_get();
    timer = lv_timer_create(tick, 500, NULL);
}

static void destroy(void) { lv_timer_delete(timer); }

const screen_t screen_briefing = { .create = create, .destroy = destroy, .ring = { 0xff8d5c, 0xffc15a } };

void briefing_open(void)
{
    unsaid = true;
    screen_open(&screen_briefing);
    say();
}
