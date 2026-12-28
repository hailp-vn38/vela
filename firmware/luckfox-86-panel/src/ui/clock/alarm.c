#include "alarm.h"
#include "backlight.h"
#include "lang.h"
#include "music_data.h"
#include "player.h"
#include "speaker.h"
#include "stage.h"
#include "widgets.h"
#include <time.h>

#define RISE_MS 60000                         /* nhạc to dần, trời sáng dần trong bấy lâu */
#define MUSIC_WAIT_MS 20000                   /* nhạc không nhúc nhích bấy lâu thì kêu chuông */
#define MUSIC "nhạc buổi sáng nhẹ nhàng"
#define SUN_X 520

static enum { OFF, WAITING, MUSIC_ON, BELLS } state;       /* WAITING: chưa gọi nhạc */
static bool dim;
static uint32_t began, moved_at, called_at;   /* moved_at: lần cuối nhạc nhích thêm */
static int lit, at;

void alarm_start(bool dark)
{
    state = WAITING;
    began = lv_tick_get();
    dim = dark;
    lit = -1;
}

bool alarm_sound(void)
{
    player_t p;
    bool resumed = lv_tick_elaps(called_at) > 1000;         /* vừa thoại xong: nhạc đã phải im, tính giờ lại */
    called_at = lv_tick_get();
    if (state == WAITING) {
        state = MUSIC_ON;
        moved_at = called_at;
        at = 0;
        if (!music_play_query(MUSIC)) { state = BELLS; return false; }
        speaker_rise(RISE_MS);
        return true;
    }
    if (state != MUSIC_ON) return false;
    player_get(&p);
    if (p.at != at || resumed) { at = p.at; moved_at = called_at; }      /* player_ms() chạy cả lúc chưa có tiếng nên không dùng được */
    if (p.on && !p.error[0] && lv_tick_elaps(moved_at) < MUSIC_WAIT_MS) return true;
    player_stop();
    state = BELLS;
    return false;
}

void alarm_light(void)
{
    int top = backlight_get(), pct = BACKLIGHT_MIN + (top - BACKLIGHT_MIN) * (int)LV_MIN(lv_tick_elaps(began), RISE_MS) / RISE_MS;
    if (state == OFF || !dim || pct == lit) return;
    lit = pct;
    backlight_apply(pct);
}

void alarm_stop(void)
{
    if (state == OFF) return;
    if (state == MUSIC_ON) player_stop();
    speaker_rise(0);
    if (dim) backlight_apply(backlight_get());
    state = OFF;
}

/* ---- cảnh bình minh ---- */

int alarm_step(void) { return state == OFF ? ALARM_STEPS : (int)(LV_MIN(lv_tick_elaps(began), RISE_MS) * ALARM_STEPS / RISE_MS); }

static lv_color_t sky(int step)
{
    static const uint32_t KEY[] = { 0x1a1438, 0x7a3a6e, 0xff8d5c, 0xffd98a };      /* đêm, hửng, bình minh, sáng */
    int at = step * 3 * 255 / ALARM_STEPS, i = LV_MIN(at / 255, 2);
    return lv_color_mix(lv_color_hex(KEY[i + 1]), lv_color_hex(KEY[i]), (uint8_t)(at - i * 255));
}

void alarm_draw(lv_layer_t *layer, int step)
{
    static const struct { int r, mix; } RING[] = { { 400, 40 }, { 290, 90 }, { 180, 255 } };
    int y = 800 - 330 * step / ALARM_STEPS;
    lv_draw_rect_dsc_t d;
    lv_draw_rect_dsc_init(&d);
    d.radius = LV_RADIUS_CIRCLE;
    for (int i = 0; i < 3; i++) {
        lv_area_t a = { SUN_X - RING[i].r, y - RING[i].r, SUN_X + RING[i].r - 1, y + RING[i].r - 1 };
        d.bg_color = lv_color_mix(lv_color_hex(0xfff3e2), sky(step), (uint8_t)RING[i].mix);
        lv_draw_rect(layer, &d, &a);
    }
}

void alarm_build(lv_obj_t *cover, int step, const char *text, lv_event_cb_t snooze)
{
    lv_color_t dark = lv_color_hex(0x1a1530), ink = step * 2 < ALARM_STEPS ? STAGE_INK : dark;
    char clock[8];
    time_t t = time(NULL);
    struct tm tm;
    localtime_r(&t, &tm);
    lv_snprintf(clock, sizeof(clock), "%02d:%02d", tm.tm_hour, tm.tm_min);
    lv_obj_set_style_bg_color(cover, sky(step), 0);
    lv_obj_set_style_text_color(cover, ink, 0);
    lv_obj_t *l = text_at(cover, fonts_make(206), ink, 28, 200, clock);
    lv_obj_set_style_text_letter_space(l, -9, 0);
    fit_text(cover, 56, ink, 40, 232, 620, 130, text);
    lv_obj_t *b = stage_button(cover, 32, 592, 344, 96, dark, snooze);
    lv_obj_center(squeeze(lbl(b, FONT_TITLE, STAGE_INK, 0, 0, tr("Ngủ thêm 10 phút")), 304));
    squeeze(text_at(cover, FONT_TITLE, dark, 432, 651, tr("Chạm để dậy")), 210);      /* nằm trên mặt trời */
}
