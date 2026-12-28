/* Bản tin buổi sáng: mở khi tắt báo thức, server đọc lời của briefing.c. Orb và phụ đề của lớp thoại nằm trên mặt biển ở đáy.
 * Không gọi được server thì vẫn còn chữ. Chạm, hoặc yên một phút, thì về màn chính */
#include "briefing.h"
#include "forecast.h"
#include "home.h"
#include "lang.h"
#include "reminder.h"
#include "screens.h"
#include "voice.h"
#include "widgets.h"

#define SEA 548
#define LEAVE_MS 60000

static lv_timer_t *timer;
static uint32_t quiet_at;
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
    lv_obj_t *l = text_at(root, f, lv_color_hex(0x1a1530), x, baseline, text);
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
    lbl(root, icon_font(76), lv_color_hex(0x9a4a14), 32, 176, icon_utf8(forecast_icon(w->hour[hour].kind, forecast_night(w, hour))));
    lv_snprintf(text, sizeof(text), "%d°", w->hour[hour].temp);
    line(root, fonts_make(96), 128, 248, text);
    lv_snprintf(text, sizeof(text), tr("%s, %d đến %d°"), place, d->low, d->high);
    line(root, FONT_TITLE, 296, 224, text);
    weather_summary(w, hour, false, text, sizeof(text));
    line(root, FONT_TITLE, 36, 304, text);
}

static void create(lv_obj_t *root)
{
    char a[64], b[160];
    int work[BRIEFING_WORK];
    time_t now = time(NULL);
    int n = briefing_work(now, work);
    lv_obj_t *sky = box(root, 720, 720, lv_color_hex(0xffd98a)), *sea = box(root, 720, 720 - SEA, lv_color_hex(0x1a1438));
    lv_obj_set_style_radius(sky, 0, 0);
    lv_obj_set_style_radius(sea, 0, 0);
    lv_obj_set_pos(sea, 0, SEA);
    lv_obj_remove_flag(sea, LV_OBJ_FLAG_CLICKABLE);
    lv_obj_add_event_cb(sky, leave, LV_EVENT_CLICKED, NULL);

    briefing_day(now, a, sizeof(a), b, sizeof(b));
    line(sky, fonts_make(56), 36, 84, a);
    line(sky, FONT_TITLE, 38, 134, b);
    weather(sky);
    if (!n) line(sky, FONT_TITLE, 36, 372, tr("Hôm nay không có lời nhắc"));
    for (int i = 0; i < n && i < BRIEFING_WORK; i++) {
        reminder_clock(reminder[work[i]].at, a, sizeof(a));
        line(sky, FONT_TITLE, 36, 372 + 44 * i, a);
        line(sky, FONT_TITLE, 36 + text_px(30) * 104 / 30, 372 + 44 * i, reminder[work[i]].text);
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
