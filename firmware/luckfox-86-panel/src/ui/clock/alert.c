#include "alert.h"
#include "alarm.h"
#include "briefing.h"
#include "chime.h"
#include "city.h"
#include "countdown.h"
#include "lang.h"
#include "land.h"
#include "player.h"
#include "quiet.h"
#include "reminder.h"
#include "screens.h"
#include "stage.h"
#include "voice.h"
#include "widgets.h"
#include <math.h>
#include <string.h>

#define KEEP (REMINDERS + 4)                  /* số cái chưa xem nhớ được: mọi lời nhắc; đầy thì bỏ hẹn giờ cũ nhất */
#define RING_MS 8000
#define BELLS 7                               /* số hồi chuông, mỗi giây rưỡi một hồi */
#define BELL_MS 1500
#define STEP_MS 400                           /* vòng âm lan ra từng nấc: vẽ lại cả màn nên không chạy mượt liên tục */
#define SWING_MS 80
#define WAKE_LATE 1800                        /* báo thức lỡ quá bấy nhiêu giây (panel vừa có điện lại) thì chỉ nhắc như thường */
#define SNOOZE 10
#define BELL_X 540
#define BELL_Y 540

extern const unsigned char bell_data[], hourglass_data[];
extern const size_t bell_size, hourglass_size;

typedef struct { uint32_t bg, ring[3], ink, soft, icon; } look_t;      /* soft: chữ nhỏ */
typedef struct { bool count, wake; int id; char at[24], text[REMINDER_TEXT]; time_t due; } item_t;         /* id: của lời nhắc; 0 = hẹn giờ, demo */

/* theo thứ tự: đang reo, đã yên, ban đêm */
static const look_t REMIND[3] = {
    { 0xffc15a, { 0xfab24e, 0xf5a043, 0xee8c3c }, 0x1a1530, 0x1a1530, 0x1a1530 },
    { 0xffc15a, { 0xfdbb55, 0xfbb450, 0xf9ad4b }, 0x1a1530, 0x1a1530, 0x1a1530 },
    { 0x000000, { 0x0d0805, 0x180f08, 0x26170b }, 0xffc15a, 0xa8682c, 0xa8682c },
};
static const look_t COUNT[3] = {
    { 0x7fe0b8, { 0x70d1aa, 0x61c19b, 0x51b08a }, 0x1a1530, 0x1a1530, 0x1a1530 },
    { 0x7fe0b8, { 0x7bdbb3, 0x76d5ad, 0x71cfa7 }, 0x1a1530, 0x1a1530, 0x1a1530 },
    { 0x000000, { 0x050d0a, 0x0a1a14, 0x10271f }, 0x7fe0b8, 0x4b9c80, 0x4b9c80 },
};

static item_t item[KEEP];
static int count, rings;
static int bells;                             /* số hồi còn phải kêu */
static uint32_t rang_at, bell_at;
static const look_t *look;                    /* NULL: đang vẽ báo thức */
static int dawn;                              /* nấc bình minh đang vẽ */
static bool briefing;                         /* vừa tắt báo thức buổi sáng: xong hết chuông thì mở bản tin */
static lv_obj_t *cover, *icon, *at_lbl, *mic;

static bool waking(void) { return count && item[count - 1].wake; }
static bool ringing(void) { return lv_tick_elaps(rang_at) < (waking() ? ALARM_MS : RING_MS); }

/* Màu của hai cảnh kia; how: 0 đang reo, 1 đã yên, 2 ban đêm. Mỗi theme, mỗi cảnh một ô nhớ, vì tick() so con trỏ để biết phải dựng lại */
static const look_t *themed(bool timer, int how)
{
    static look_t out[2][2][3][SCENES];
    scene_t s = scene_now();
    const land_t *c = land_of(s);
    look_t *l = &out[city_on()][timer][how][s];
    if (city_on()) {
        uint32_t glow = timer ? 0x7fe0b8 : 0xffc15a, ink = how == 2 ? glow : 0xffffff;
        *l = (look_t){ how == 2 ? 0 : timer ? 0x0a3a2e : 0x5a3408, { glow, glow, glow }, ink, ink, ink };
        return l;
    }
    uint32_t bg = timer ? c->water : c->ripe, ink = timer ? land_wet(c) : LAND_DARK, far = timer ? c->sky[1] : c->tier[c->light ? 2 : 0];
    if (how == 2) *l = (look_t){ 0, { 0x0a1310, 0x101f19, 0x16302a }, timer ? 0x8fd6cf : c->ripe, scene_mix(timer ? 0x8fd6cf : c->ripe, 0, 25), timer ? 0x8fd6cf : c->ripe };
    else *l = (look_t){ bg, { scene_mix(bg, far, how ? 8 : 20), scene_mix(bg, far, how ? 16 : 40), scene_mix(bg, far, how ? 24 : 62) }, ink, ink, ink };
    return l;
}

static const look_t *pick_look(void)
{
    time_t t = time(NULL);
    struct tm tm;
    localtime_r(&t, &tm);
    bool night = tm.tm_year + 1900 >= 2024 && reminder_night(tm.tm_hour);
    int how = night ? 2 : ringing() ? 0 : 1;
    if (theme_get() != THEME_BAY) return themed(item[count - 1].count, how);
    return &(item[count - 1].count ? COUNT : REMIND)[how];
}

/* Ảnh thành phố nhuốm màu, chỉ giữ lúc đang báo */
static lv_draw_buf_t *photo;
static uint32_t photo_tint;
static scene_t photo_scene;

static void take_photo(bool on)
{
    uint32_t tint = count && item[count - 1].count ? 0x0a5a45 : 0x8a4e08;
    on = on && city_on() && look && look->bg;
    if (on && photo && tint == photo_tint && photo_scene == scene_now()) return;
    if (photo) lv_draw_buf_destroy(photo);
    photo = NULL;
    if (!on) return;
    photo_tint = tint;
    photo_scene = scene_now();
    photo = city_paint(photo_scene, &(city_t){ .tint = tint, .opa = 60 });
}

static void draw_city(lv_layer_t *l)
{
    static const int R[3] = { 470, 330, 205 };
    if (photo) {
        lv_draw_image_dsc_t d;
        lv_draw_image_dsc_init(&d);
        d.src = photo;
        lv_draw_image(l, &d, &(lv_area_t){ 0, 0, 719, 719 });
    }
    lv_draw_rect_dsc_t d;
    lv_draw_rect_dsc_init(&d);
    d.radius = LV_RADIUS_CIRCLE;
    d.border_width = 3;
    for (int i = 3 - rings; look && i < 3; i++) {
        d.bg_color = d.border_color = lv_color_hex(look->ring[i]);
        d.bg_opa = photo ? 30 : 13;
        d.border_opa = (lv_opa_t)((65 + 55 * i) * (photo ? 100 : 60) / 100);
        lv_area_t a = { BELL_X - R[i], BELL_Y - R[i], BELL_X + R[i] - 1, BELL_Y + R[i] - 1 };
        lv_draw_rect(l, &d, &a);
    }
}

/* Bậc ruộng dưới chân chuông */
static void draw_ground(lv_event_t *e) { land_tier(lv_event_get_layer(e), land_of(scene_now()), 616, 1, look && look->bg ? land_of(scene_now())->tier[4] : 0x07110d); }

static void draw_rings(lv_event_t *e)
{
    static const int R[3] = { 560, 400, 250 };
    if (waking()) { alarm_draw(lv_event_get_layer(e), dawn); return; }
    if (city_on()) { draw_city(lv_event_get_layer(e)); return; }
    lv_draw_rect_dsc_t d;
    lv_draw_rect_dsc_init(&d);
    d.radius = LV_RADIUS_CIRCLE;
    for (int i = 3 - rings; look && i < 3; i++) {
        lv_area_t a = { BELL_X - R[i], BELL_Y - R[i], BELL_X + R[i] - 1, BELL_Y + R[i] - 1 };
        d.bg_color = lv_color_hex(look->ring[i]);
        lv_draw_rect(lv_event_get_layer(e), &d, &a);
    }
}

static void update_at(void)
{
    const item_t *it = &item[count - 1];
    int min = (int)(time(NULL) - it->due) / 60;
    char text[64];
    if (min < 1) lv_snprintf(text, sizeof(text), "%s", it->at);
    else if (min < 60) lv_snprintf(text, sizeof(text), tr("%s, %d phút trước"), it->at, min);
    else if (min < 1440) lv_snprintf(text, sizeof(text), tr("%s, %d giờ trước"), it->at, min / 60);
    else lv_snprintf(text, sizeof(text), tr_n("%s, %d ngày trước", min / 1440), it->at, min / 1440);
    if (strcmp(lv_label_get_text(at_lbl), text)) lv_label_set_text(at_lbl, text);
}

static void snooze(lv_event_t *e) { (void)e; alert_snooze(SNOOZE); }

static void build(void)
{
    const item_t *it = &item[count - 1];
    lv_obj_clean(cover);
    if (it->wake) {
        look = NULL;
        take_photo(false);
        dawn = alarm_step();
        alarm_build(cover, dawn, it->text, snooze);
        return;
    }
    alarm_clear();
    look = pick_look();
    take_photo(true);
    lv_obj_set_style_bg_color(cover, lv_color_hex(look->bg), 0);
    lv_obj_set_style_text_color(cover, lv_color_hex(look->soft), 0);
    icon = it->count ? stage_picture(cover, hourglass_data, hourglass_size, true) : stage_picture(cover, bell_data, bell_size, true);
    int half = it->count ? 125 : 132;
    lv_obj_set_pos(icon, BELL_X - half, BELL_Y - half);
    lv_image_set_pivot(icon, half, 30);
    lv_obj_set_style_image_recolor(icon, lv_color_hex(look->icon), 0);
    lv_obj_set_style_image_recolor_opa(icon, LV_OPA_COVER, 0);
    at_lbl = ink(text_at(cover, fonts_make(42), lv_color_black(), 40, 74, ""));
    fit_text(cover, 150, lv_color_hex(look->ink), 36, 96, 650, 326, it->text);
    if (land_on()) {
        lv_obj_t *ground = box(cover, 720, 112, lv_color_black());
        lv_obj_set_y(ground, 608);
        lv_obj_set_style_bg_opa(ground, 0, 0);
        lv_obj_remove_flag(ground, LV_OBJ_FLAG_CLICKABLE);
        lv_obj_add_event_cb(ground, draw_ground, LV_EVENT_DRAW_MAIN, NULL);
    }
    lv_obj_t *hint = ink(text_at(cover, FONT_TITLE, lv_color_black(), 40, 677, tr("Chạm để tắt")));
    if (land_on() && look->bg) lv_obj_set_style_text_color(hint, lv_color_hex(land_of(scene_now())->ink), 0);
    mic = ink(wake_mic(cover, 624));
    update_at();
}

static void forget(int i) { memmove(item + i, item + i + 1, sizeof(item[0]) * (size_t)(--count - i)); }

/* Cái trên cùng chỉ hiện, không reo */
static void hush(void)
{
    bells = 0;
    alarm_stop();
    rang_at = lv_tick_get() - ALARM_MS;
    rings = 3;
}

static void push(bool is_count, bool wake, int id, time_t due, const char *at, const char *text)
{
    int old = 0;
    if (id) for (int i = count - 1; i >= 0; i--) if (item[i].id == id) forget(i);      /* chưa ai tắt mà đã tới lần lặp sau */
    if (count == KEEP) {
        while (item[old].id) old++;           /* lời nhắc không bao giờ chiếm hết KEEP */
        forget(old);
    }
    bool silent = quiet_on() && !wake && !is_count;         /* không làm phiền: chỉ hiện, màn đang nghỉ thì để nghỉ */
    /* báo thức đang reo thì cái khác đợi tới khi nó tắt; hẹn giờ đang reo thì lời nhắc im lặng cũng đợi */
    bool below = count && !wake && (waking() ? ringing() : silent && (ringing() || bells));
    item_t *it = &item[count++];
    if (below) { *it = it[-1]; it--; }
    *it = (item_t){ .count = is_count, .wake = wake, .id = id, .due = due };
    lv_strlcpy(it->at, at, sizeof(it->at));
    lv_strlcpy(it->text, text, sizeof(it->text));
    if (below) return;
    if (silent) {
        hush();
        build();
        lv_obj_remove_flag(cover, LV_OBJ_FLAG_HIDDEN);
        return;
    }
    rang_at = lv_tick_get();
    rings = 1;
    bells = wake ? 0 : BELLS;
    bell_at = rang_at - BELL_MS;
    if (wake) alarm_start(screensaver_active());
    else alarm_stop();
    build();
    lv_obj_remove_flag(cover, LV_OBJ_FLAG_HIDDEN);
    screensaver_hide();
    if (wake) alarm_light();                  /* màn chờ vừa trả đèn nền về mức thường */
}

void alert_reminder(const char *at, const char *text) { push(false, false, 0, time(NULL), at, text); }

static void countdown_done(int i)
{
    int s = countdown[i].total;
    char at[24];
    countdown_cancel(i);
    if (s < 60) lv_snprintf(at, sizeof(at), tr("Hết %d giây"), s);
    else if (s < 6000 || s % 3600) lv_snprintf(at, sizeof(at), tr("Hết %d phút"), s / 60);
    else lv_snprintf(at, sizeof(at), tr("Hết %d giờ"), s / 3600);
    push(true, false, 0, time(NULL), at, countdown[i].text);
}

static void ring(int i)
{
    char at[8];
    reminder_clock(reminder[i].at, at, sizeof(at));
    push(false, reminder[i].wake && time(NULL) - reminder[i].at < WAKE_LATE, reminder[i].id, reminder[i].at, at, reminder[i].text);
}

bool alert_active(void) { return count > 0; }

void alert_get(const char **at, const char **text, bool *is_count)
{
    *at = item[count - 1].at;
    *text = item[count - 1].text;
    *is_count = item[count - 1].count;
}

static void drop(void)
{
    hush();                                   /* cái nằm dưới đã reo hoặc đã bị báo thức át: chỉ hiện */
    if (--count) { build(); return; }
    lv_obj_add_flag(cover, LV_OBJ_FLAG_HIDDEN);
    lv_obj_clean(cover);
    look = NULL;
    take_photo(false);
    alarm_clear();
}

void alert_close(void)
{
    if (!count) return;
    reminder_done(item[count - 1].id);
    drop();
}

bool alert_snooze(int minutes)
{
    const item_t *it = &item[count - 1];
    if (it->id) reminder_snooze(it->id, minutes * 60);
    else if (countdown_start(minutes * 60, it->text) < 0) return false;
    drop();
    return true;
}

static void tap(lv_event_t *e)
{
    (void)e;
    if (waking() && briefing_hour(time(NULL))) briefing = true;
    alert_close();
}

static void wake_tick(void)
{
    bool on = ringing();
    if (on) {
        lv_display_trigger_activity(NULL);
        alarm_light();
        if (voice_get(NULL, 0) == VOICE_IDLE && !alarm_sound() && !bells && lv_tick_elaps(bell_at) >= BELL_MS) bells = 1;
    } else alarm_stop();
    static int minute;
    int now = (int)(time(NULL) / 60);
    if (screensaver_active() || (alarm_step() == dawn && now == minute)) return;
    for (lv_indev_t *i = NULL; (i = lv_indev_get_next(i)); ) if (lv_indev_get_state(i) == LV_INDEV_STATE_PRESSED) return;      /* đừng xóa nút đang bấm */
    minute = now;
    build();
}

static void tick(lv_timer_t *t)
{
    (void)t;
    for (int i = 0; i < COUNTDOWNS; i++) if (countdown[i].on && !countdown_left(i)) countdown_done(i);
    for (int i = 0; i < reminder_count; i++) if (reminder_due(i, time(NULL))) ring(i);
    for (int i = count - 1; i >= 0; i--) {    /* lời nhắc vừa bị bỏ từ trang web hoặc bằng giọng nói: thôi reo */
        if (!item[i].id || reminder_find(item[i].id) >= 0) continue;
        if (i == count - 1) drop();
        else forget(i);
    }
    player_hold(HOLD_ALERT, count && (bells || lv_tick_elaps(bell_at) < BELL_MS));      /* nhạc im trong lúc chuông kêu */
    if (!count && briefing) { briefing = false; briefing_open(); }
    if (!count) return;
    if (bells && !waking() && !item[count - 1].count && quiet_on()) hush();      /* vừa bật không làm phiền lúc lời nhắc đang chờ kêu */
    if (bells && voice_get(NULL, 0) == VOICE_IDLE && lv_tick_elaps(bell_at) >= BELL_MS) {      /* đang thoại thì đợi thoại xong mới kêu */
        bells--;
        bell_at = lv_tick_get();
        chime_ring();
    }
    if (waking()) { wake_tick(); return; }
    uint32_t ms = lv_tick_elaps(rang_at);
    bool on = ringing();
    if (on) lv_display_trigger_activity(NULL);
    else if (screensaver_active()) return;
    if (pick_look() != look) build();
    int want = on ? (int)(ms / STEP_MS % 4) + 1 : 3;
    want = LV_MIN(want, 3);
    if (want != rings) { rings = want; lv_obj_invalidate(cover); }
    if (!item[count - 1].count) lv_image_set_rotation(icon, on ? (int)(140 * sinf((float)ms / 130)) : 0);
    wake_mic_update(mic);
    update_at();
}

void alert_init(void)
{
    cover = box(lv_layer_top(), 720, 720, lv_color_black());
    lv_obj_set_style_radius(cover, 0, 0);
    lv_obj_add_flag(cover, LV_OBJ_FLAG_CLICKABLE | LV_OBJ_FLAG_HIDDEN);
    lv_obj_add_event_cb(cover, tap, LV_EVENT_CLICKED, NULL);
    lv_obj_add_event_cb(cover, draw_rings, LV_EVENT_DRAW_MAIN_END, NULL);
    lv_timer_create(tick, SWING_MS, NULL);
}
